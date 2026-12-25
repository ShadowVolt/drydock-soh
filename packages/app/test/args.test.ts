// SPDX-License-Identifier: MIT
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { fileFromArgv, onSecondLaunch, secondLaunch } from '../src/main/args';

describe('args', () => {
  it('the design to open is the last argument that is an existing .soh file', () => {
    const has = (p: string) => p.toLowerCase().endsWith('.soh');
    expect(fileFromArgv(['electron', '.', '/x/A.SoH'], has)).toBe('/x/A.SoH');
    expect(fileFromArgv(['electron', '.', '/x/a.soh', '--inspect', '--remote-debugging-port=9222'], has)).toBe('/x/a.soh');
    expect(fileFromArgv(['electron', '.', '/x/A.SOH', '/y/B.soh'], has)).toBe('/y/B.soh');
    expect(fileFromArgv(['electron', '.'], has)).toBeNull();
    expect(fileFromArgv(['electron', '.', '/x/notes.txt'], () => true)).toBeNull();
    expect(fileFromArgv(['electron', '.', '/x/gone.soh'], () => false)).toBeNull();
  });
});

describe('a second launch', () => {
  const cwd = resolve('launched-here');
  const abs = resolve('elsewhere', 'Ship.SoH');
  // A second launch's command line on Windows carries Chromium's own switches after the program.
  const switches = ['--allow-file-access-from-files', '--original-process-start-time=13379999999999999'];

  it('a second launch with no file asks for a new window; with an existing file, that file; with a missing file, a new window', () => {
    const none = (): boolean => false;
    expect(secondLaunch(['Drydock.exe'], cwd, none)).toEqual({ kind: 'window' });
    expect(secondLaunch(['Drydock.exe', ...switches], cwd, () => true)).toEqual({ kind: 'window' });
    // A dev launch's "." is the app folder, not a design.
    expect(secondLaunch(['electron', '.', ...switches], cwd, () => true)).toEqual({ kind: 'window' });
    expect(secondLaunch(['Drydock.exe', ...switches, abs], cwd, (p) => p === abs)).toEqual({ kind: 'file', path: abs });
    // A relative path is from where the second launch was started, and checked there.
    const rel = join(cwd, 'Near.SoH');
    expect(secondLaunch(['Drydock.exe', 'Near.SoH'], cwd, (p) => p === rel)).toEqual({ kind: 'file', path: rel });
    expect(secondLaunch(['Drydock.exe', 'Near.SoH'], cwd, (p) => p === 'Near.SoH')).toEqual({ kind: 'window' });
    expect(secondLaunch(['Drydock.exe', abs], cwd, none)).toEqual({ kind: 'window' });
  });

  it('the second-instance handler makes its window before it returns, with no await (a modal up elsewhere never holds it)', () => {
    const calls: string[] = [];
    const d = { exists: (p: string) => p === abs, openFile: (p: string) => void calls.push(`file ${p}`), openWindow: () => void calls.push('window') };
    expect(onSecondLaunch(['Drydock.exe', ...switches], cwd, d)).toBeUndefined();
    expect(calls).toEqual(['window']);
    expect(onSecondLaunch(['Drydock.exe', abs], cwd, d)).toBeUndefined();
    expect(calls).toEqual(['window', `file ${abs}`]);
    // A missing file opens a window, never nothing.
    onSecondLaunch(['Drydock.exe', resolve('gone', 'Gone.SoH')], cwd, d);
    expect(calls).toEqual(['window', `file ${abs}`, 'window']);
  });
});
