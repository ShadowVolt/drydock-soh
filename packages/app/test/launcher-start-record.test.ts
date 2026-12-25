// SPDX-License-Identifier: MIT
// start_drydock refuses a record that doesn't match the file on disk, and starts nothing.
import { appendFileSync, chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { core, isError, layout, onWindows, record, setupLauncherTests, setupStandIn, sha, standInDir, standInExe, standInRig, standInScript, start, stopStandIn, textOf, codeOf } from './launcher-helpers';

setupLauncherTests();
setupStandIn();

describe("the launcher's start_drydock", () => {
  it('with no location recorded it says to start Drydock once by hand, and takes no path from the call', async () => {
    const r = await standInRig('on');
    const answer = await start(r, { path: standInExe, exe: standInExe });
    expect(isError(answer)).toBe(true);
    expect(textOf(answer)).toBe(TEXT.claude.start.noRecord);
    await new Promise((res) => setTimeout(res, 500));
    expect(existsSync(join(r.dir, 'standin.pid'))).toBe(false);
  });

  it('a bad record is refused and nothing starts: relative, missing, wrong name, oversized, not the shape the app writes', async () => {
    const r = await standInRig('on');
    const elsewhere = join(r.dir, onWindows ? 'NotDrydock.exe' : 'notdrydock');
    copyFileSync(standInExe, elsewhere);
    if (!onWindows) chmodSync(elsewhere, 0o755);
    const unpatched = join(r.dir, 'plain');
    mkdirSync(unpatched);
    const node = join(unpatched, onWindows ? 'Drydock.exe' : 'drydock');
    // Named Drydock but with Node's ProductName (Windows); elsewhere the name alone decides.
    if (onWindows) copyFileSync(process.execPath, node);
    const cases: [string, () => void][] = [
      ['relative', () => record(r.dir, onWindows ? 'Drydock.exe' : 'drydock')],
      ['missing', () => record(r.dir, join(r.dir, 'gone', onWindows ? 'Drydock.exe' : 'drydock'))],
      ['wrong name', () => record(r.dir, elsewhere)],
      ['oversized', () => writeFileSync(join(r.dir, core().LOCATION_FILE), JSON.stringify({ drydock: 1, exe: standInExe, pad: 'p'.repeat(5000) }))],
      ['not JSON', () => writeFileSync(join(r.dir, core().LOCATION_FILE), 'C:\\Drydock.exe')],
      ['no drydock mark', () => writeFileSync(join(r.dir, core().LOCATION_FILE), JSON.stringify({ exe: standInExe, sha256: sha(standInExe) }))],
      ['no hash', () => writeFileSync(join(r.dir, core().LOCATION_FILE), JSON.stringify({ drydock: 1, exe: standInExe }))],
      ['a hash of another shape', () => record(r.dir, standInExe, sha(standInExe).toUpperCase())],
      // Not Node's: on Linux the stand-in is a byte-for-byte copy of Node, so that would be its own hash.
      ['a hash of another file', () => record(r.dir, standInExe, sha(standInScript))],
      ['with ..', () => record(r.dir, [standInDir, '..', basename(standInDir), basename(standInExe)].join(onWindows ? '\\' : '/'))],
      ['a folder', () => record(r.dir, standInDir)],
      ...(onWindows ? ([['Node named Drydock.exe', () => record(r.dir, node)]] as [string, () => void][]) : []),
    ];
    for (const [what, write] of cases) {
      write();
      const answer = await start(r);
      expect(isError(answer), what).toBe(true);
      expect(textOf(answer), what).toBe(TEXT.claude.start.badRecord);
      expect(JSON.stringify(answer), what).not.toContain(standInDir.slice(3));
    }
    await new Promise((res) => setTimeout(res, 500));
    expect(existsSync(join(r.dir, 'standin.pid'))).toBe(false);
  });

  it('a file swapped in after the record, with the same name and ProductName, is not started; the recorded one is', async () => {
    const r = await standInRig('on');
    const folder = join(r.dir, 'app');
    mkdirSync(folder);
    layout(folder);
    const exe = join(folder, basename(standInExe));
    copyFileSync(standInExe, exe);
    if (!onWindows) chmodSync(exe, 0o755);
    try {
      record(r.dir, exe);
      // One byte changed at the end: same name, same ProductName, another file.
      const bytes = readFileSync(exe);
      bytes[bytes.length - 1] = bytes[bytes.length - 1]! ^ 0xff;
      writeFileSync(exe, bytes);
      expect(textOf(await start(r))).toBe(TEXT.claude.start.badRecord);
      await new Promise((res) => setTimeout(res, 500));
      expect(existsSync(join(r.dir, 'standin.pid'))).toBe(false);
      // Recorded again as it is now, it starts.
      record(r.dir, exe);
      expect(textOf(await start(r))).toBe(`Design: Stand-in.SoH
${TEXT.claude.start.started}`);
    } finally {
      stopStandIn(r.dir);
    }
  });

  it('packaged, app.asar and the workers beside the executable must be the ones the app hashed, and no resources/app folder may be there', async () => {
    const r = await standInRig('on');
    const folder = join(r.dir, 'pkg');
    mkdirSync(folder);
    layout(folder);
    const exe = join(folder, basename(standInExe));
    copyFileSync(standInExe, exe);
    if (!onWindows) chmodSync(exe, 0o755);
    const code = codeOf(exe);
    const runs = (): number => (existsSync(join(r.dir, 'standin.runs')) ? readFileSync(join(r.dir, 'standin.runs'), 'utf8').length : 0);
    try {
      for (const [what, file] of [['the doc worker', code.workers['doc-worker.mjs']!], ['the check worker', code.workers['check-worker.mjs']!], ['the script sandbox', code.workers['emscripten-module.wasm']!], ['app.asar', code.asar]] as const) {
        record(r.dir, exe);
        // One byte added after the record, as a text edit would.
        const before = readFileSync(file);
        appendFileSync(file, ' ');
        expect(textOf(await start(r)), what).toBe(TEXT.claude.start.badRecord);
        writeFileSync(file, before);
      }
      // A record with no hash for the app's code (an older app's): not started.
      writeFileSync(join(r.dir, core().LOCATION_FILE), JSON.stringify({ drydock: 1, exe, sha256: sha(exe) }));
      expect(textOf(await start(r))).toBe(TEXT.claude.start.badRecord);
      // Electron runs resources/app before app.asar: a folder there is refused.
      record(r.dir, exe);
      mkdirSync(join(folder, 'resources', 'app'));
      expect(textOf(await start(r))).toBe(TEXT.claude.start.badRecord);
      rmSync(join(folder, 'resources', 'app'), { recursive: true });
      await new Promise((res) => setTimeout(res, 500));
      expect(runs()).toBe(0);
      // As recorded, it starts.
      expect(textOf(await start(r))).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.started}`);
      expect(runs()).toBe(1);
    } finally {
      stopStandIn(r.dir);
    }
  });

  it.runIf(!onWindows)('an executable or record others may write is refused and nothing starts', async () => {
    const r = await standInRig('on');
    const exe = join(r.dir, 'drydock');
    copyFileSync(standInExe, exe);
    chmodSync(exe, 0o777);
    record(r.dir, exe);
    expect(textOf(await start(r))).toBe(TEXT.claude.start.badRecord);
    chmodSync(exe, 0o755);
    chmodSync(join(r.dir, core().LOCATION_FILE), 0o666);
    expect(textOf(await start(r))).toBe(TEXT.claude.start.badRecord);
    await new Promise((res) => setTimeout(res, 500));
    expect(existsSync(join(r.dir, 'standin.pid'))).toBe(false);
  });

  it.runIf(onWindows)('a folder name ending in a dot is refused, so the file checked is the file started', async () => {
    const r = await standInRig('on');
    // <dir>\a.\Drydock.exe is the stand-in, made through \\?\ as Node's file calls make it; <dir>\a\Drydock.exe is plain
    // Node. Node's file calls reach the first through "<dir>\a.\Drydock.exe", CreateProcess reaches the second.
    const long = `\\\\?\\${r.dir}`;
    mkdirSync(`${long}\\a.`);
    copyFileSync(standInExe, `${long}\\a.\\Drydock.exe`);
    layout(`${long}\\a.`);
    mkdirSync(join(r.dir, 'a'));
    copyFileSync(process.execPath, join(r.dir, 'a', 'Drydock.exe'));
    layout(join(r.dir, 'a'));
    try {
      record(r.dir, `${r.dir}\\a.\\Drydock.exe`);
      const answer = await start(r);
      expect(textOf(answer)).toBe(TEXT.claude.start.badRecord);
      await new Promise((res) => setTimeout(res, 500));
      expect(existsSync(join(r.dir, 'standin.pid'))).toBe(false);
    } finally {
      stopStandIn(r.dir);
      rmSync(`${long}\\a.`, { recursive: true, force: true });
    }
  });
});
