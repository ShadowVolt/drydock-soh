// SPDX-License-Identifier: MIT
// Help with bug reports and the first run: no path with the user's folder and no name gets into the diagnostics, the
// log drops its oldest lines at the limit, and the welcome shows once.
import { mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { diagnosticsText, type Collected } from '../src/main/diagnostics';
import { ErrorLog, LOG_LIMIT_BYTES } from '../src/main/error-log';
import { homeAsTilde, redact } from '../src/main/redact';
import type { WinId } from '../src/main/tabs';
import { Welcome } from '../src/main/welcome';
import { DEFAULT_SETTINGS } from '../src/shared/ipc';

const who = { home: 'C:\\Users\\Quillon Vex', user: 'Quillon Vex' };
const names = ['Night Heron', 'Captain Berth', 'Fleet Stuff'];

const MESSAGES = [
  "ENOENT: no such file or directory, open 'C:\\Users\\Quillon Vex\\Fleet Stuff\\Night Heron.SoH'",
  'open C:/Users/Quillon%20Vex/Fleet Stuff (old)/Night Heron.SoH failed',
  'at save (file:///C:/Users/Quillon%20Vex/app/dist/main/main.js:12:3)',
  '{"path":"C:\\\\Users\\\\Quillon Vex\\\\Night Heron.SoH"}',
  'room Captain Berth of Night Heron has no floor',
  '\\\\server\\Fleet Stuff\\x.png is gone',
  '/home/quillon/ships/heron.SoH',
  'Night Heron.SoH couldn\'t be read',
];

describe('the diagnostics', () => {
  it('hold no user folder and no name, from faults, settings or the design', () => {
    const c: Collected = {
      version: '1.0.0', build: 'abc', electron: '45', chrome: '1', system: 'Windows_NT 10', processor: '8 x cpu', memoryGb: 16, graphics: [],
      settings: {
        ...DEFAULT_SETTINGS,
        recentFiles: ['C:\\Users\\Quillon Vex\\Night Heron.SoH'],
        recentProjects: ['C:\\Users\\Quillon Vex\\Fleet Stuff'],
        libraryHookDir: 'C:\\Users\\Quillon Vex\\hook',
        eyeHeightFrom: 'Quillon Vex.chr',
      },
      faults: MESSAGES.map((msg, i) => ({ t: `2026-01-01T00:00:0${i}Z`, src: 'main' as const, msg })),
      design: { parts: 3, byType: { Hull: 2, Room: 1 }, triangles: 40, hullFt: [10, 20, 30], modelFt: null, fileBytes: 900, names },
      names: [],
      who,
    };
    const text = diagnosticsText(c);
    for (const secret of ['Quillon', 'quillon', 'Vex', 'Night', 'Heron', 'heron', 'Captain', 'Berth', 'Fleet', 'server', 'Users']) expect(text).not.toContain(secret);
    expect(text).toContain('Hull: 2');
    expect(text).toContain('main.js:12:3');
  });

  it('keep what says where a fault was', () => {
    expect(redact('TypeError: x is not a function\n    at run (C:\\Program Files (x86)\\Drydock\\app.asar\\dist\\main\\main.js:4:5)', who, [])).toContain('main.js:4:5');
    expect(homeAsTilde('C:\\Users\\Quillon Vex\\a', who)).toBe('~\\a');
    // The folder has another name than the account, and stands alone.
    expect(redact('no such user: qvex', { home: 'C:\\Users\\qvex', user: 'Quillon Vex' }, [])).toBe('no such user: <name>');
  });
});

describe('the error log and the welcome', () => {
  let dir = '';
  beforeEach(() => void (dir = mkdtempSync(join(tmpdir(), 'drydock-log-'))));
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  it('drops the oldest faults past its limit and leaves out a repeat', () => {
    const log = new ErrorLog(dir, who);
    for (let i = 0; i < 200; i++) log.add('main', `${i} ${'x'.repeat(3000)}`);
    log.add('main', 'last');
    log.add('main', 'last');
    expect(statSync(log.file).size).toBeLessThanOrEqual(LOG_LIMIT_BYTES);
    const got = log.newest(1000);
    expect(got.filter((f) => f.msg === 'last')).toHaveLength(1);
    expect(got[0]!.msg.startsWith('0 ')).toBe(false);
  });

  it('shows the welcome once, and again when asked', () => {
    const [a, b] = [1 as WinId, 2 as WinId];
    const first = new Welcome(dir);
    expect(first.shows(a, true)).toBe(true);
    expect(first.shows(b, true)).toBe(false);
    expect(first.shows(a, false)).toBe(false);
    expect(first.shows(a, true)).toBe(false);
    const next = new Welcome(dir);
    expect(next.shows(a, true)).toBe(false);
    next.askAgain();
    expect(next.shows(b, true)).toBe(true);
  });
});
