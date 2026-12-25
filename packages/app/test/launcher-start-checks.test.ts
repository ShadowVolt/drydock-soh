// SPDX-License-Identifier: MIT
// start_drydock's checks on paths, owners and hashes, and its other answers.
import { spawn } from 'node:child_process';
import { appendFileSync, chmodSync, cpSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { SOURCE_DIR, core, fakeHost, isError, list, onWindows, record, require, rig, setupLauncherTests, setupStandIn, sha, standInExe, standInRig, start, textOf, withStart } from './launcher-helpers';

setupLauncherTests();
setupStandIn();

describe("the launcher's start_drydock", () => {
  it('only plain absolute paths pass: no relative, UNC, device, stream, . or .. forms', () => {
    const { plainAbsolute } = core();
    expect(plainAbsolute('C:\\Apps\\Drydock\\Drydock.exe', 'win32')).toBe(true);
    for (const bad of ['Drydock.exe', 'Apps\\Drydock.exe', 'C:Drydock.exe', 'C:/Apps/Drydock.exe', '\\\\host\\share\\Drydock.exe', '\\\\?\\C:\\Drydock.exe', '\\\\.\\C:\\Drydock.exe', 'C:\\Apps\\..\\Drydock.exe', 'C:\\Apps\\.\\Drydock.exe', 'C:\\Apps\\\\Drydock.exe', 'C:\\Apps\\Drydock.exe:x', 'C:\\Apps\\Drydock.exe\0', '', 42, null,
      // A part ending in a dot or a space (CreateProcess strips them, Node's file calls don't), or a device name.
      'C:\\Apps.\\Drydock.exe', 'C:\\Apps \\Drydock.exe', 'C:\\Apps\\Drydock.exe.', 'C:\\CON\\Drydock.exe', 'C:\\Apps\\nul.exe\\Drydock.exe', 'C:\\Apps\\com1\\Drydock.exe', 'C:\\Apps\\LPT9.txt\\Drydock.exe']) {
      expect(plainAbsolute(bad, 'win32'), JSON.stringify(bad)).toBe(false);
    }
    expect(plainAbsolute('/opt/Drydock/drydock', 'linux')).toBe(true);
    for (const bad of ['drydock', 'opt/drydock', '/opt/../drydock', '/opt/./drydock', '/opt//drydock', '/opt/drydock/', `/${'x'.repeat(2000)}`]) {
      expect(plainAbsolute(bad, 'linux'), bad).toBe(false);
    }
  });

  it('the recorded path is resolved once, through links and junctions, and that one path is what is checked and started', () => {
    const { resolved, readLocation } = core();
    const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'drydock-resolve-')));
    try {
      mkdirSync(join(dir, 'real'));
      const exe = join(dir, 'real', onWindows ? 'Drydock.exe' : 'drydock');
      writeFileSync(exe, '');
      symlinkSync(join(dir, 'real'), join(dir, 'link'), 'junction');
      const via = join(dir, 'link', basename(exe));
      expect(resolved(via, process.platform)).toBe(exe);
      expect(resolved(join(dir, 'gone'), process.platform)).toBe(null);
      record(dir, via);
      expect(readLocation([dir], process.platform)).toMatchObject({ exe });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('the started app never gets ELECTRON_RUN_AS_NODE, which would make it Node', () => {
    const env = core().appEnv({ PATH: 'p', ELECTRON_RUN_AS_NODE: '1', electron_run_as_node: '1', DRYDOCK_USER_DATA: 'd' });
    expect(env).toEqual({ PATH: 'p', DRYDOCK_USER_DATA: 'd' });
  });

  it('is listed while the app is absent, after the build list, with its annotations', async () => {
    const r = await rig();
    const listed = (await r.client.listTools()).tools;
    expect(listed).toEqual(withStart(list.tools));
    expect(listed.at(-1)?.annotations).toEqual({ title: TEXT.claude.start.title, readOnlyHint: false, destructiveHint: false, idempotentHint: true, openWorldHint: false });
    // And still listed, once, after the app's own list replaces the build's.
    await r.startApp();
    await r.call('get_design_summary');
    expect((await r.client.listTools()).tools.filter((t) => t.name === 'start_drydock').length).toBe(1);
  });

  it('only a file the user alone may change is hashed and started, and only a record the user alone may change is read (not Windows)', () => {
    const { ownedSafely } = core();
    expect(ownedSafely({ uid: 1000, mode: 0o100755 }, 1000)).toBe(true);
    expect(ownedSafely({ uid: 1000, mode: 0o100600 }, 1000)).toBe(true);
    expect(ownedSafely({ uid: 1001, mode: 0o100755 }, 1000)).toBe(false);
    expect(ownedSafely({ uid: 1000, mode: 0o100775 }, 1000)).toBe(false);
    expect(ownedSafely({ uid: 1000, mode: 0o100757 }, 1000)).toBe(false);
    // Root's own install (a system package) may be started; root's record is not the app's.
    expect(ownedSafely({ uid: 0, mode: 0o100755 }, 1000, true)).toBe(true);
    expect(ownedSafely({ uid: 0, mode: 0o100755 }, 1000)).toBe(false);
    expect(ownedSafely({ uid: 0, mode: 0o100777 }, 1000, true)).toBe(false);
  });

  it('a copy that hands over to one already open with the connection off is answered at once, not after the wait', async () => {
    const r = await standInRig('exit0', 20_000);
    record(r.dir, standInExe);
    const began = Date.now();
    expect(textOf(await start(r))).toBe(TEXT.claude.start.connectOff);
    expect(Date.now() - began).toBeLessThan(10_000);
  });

  it('an app that closes again at once is answered plainly', async () => {
    const r = await standInRig('crash', 20_000);
    record(r.dir, standInExe);
    const answer = await start(r);
    expect(isError(answer)).toBe(true);
    expect(textOf(answer)).toBe(TEXT.claude.start.closed);
  });

  it('with the app already running it says so and names the design, and starts nothing', async () => {
    const r = await standInRig('on');
    record(r.dir, standInExe);
    const host = fakeHost();
    await r.startApp({ ...host, call: async (name) => ({ text: `Design: Open.SoH\nran ${name}` }) });
    const answer = await start(r);
    expect(isError(answer)).toBe(false);
    expect(textOf(answer)).toBe(`Design: Open.SoH\n${TEXT.claude.start.alreadyOpen}`);
    await new Promise((res) => setTimeout(res, 500));
    expect(existsSync(join(r.dir, 'standin.pid'))).toBe(false);
  });

  it("from a checkout, Electron's executable is started with the app folder found beside it, never one from the file", () => {
    const root = realpathSync.native(mkdtempSync(join(tmpdir(), 'drydock-checkout-')));
    try {
      const dist = join(root, 'node_modules', 'electron', 'dist');
      mkdirSync(dist, { recursive: true });
      const app = join(root, 'packages', 'app');
      mkdirSync(join(app, 'dist', 'main'), { recursive: true });
      const electronExe = join(dist, onWindows ? 'electron.exe' : 'electron');
      if (onWindows) linkSync(require.resolve('electron/dist/electron.exe'), electronExe);
      else {
        writeFileSync(electronExe, '');
        chmodSync(electronExe, 0o755);
      }
      const platform = process.platform;
      // No app package beside it: not Drydock.
      expect(core().startPlan(electronExe, platform)).toBe(null);
      const pkg = { name: '@drydock-soh/app', main: 'dist/main/main.js' };
      writeFileSync(join(app, 'package.json'), JSON.stringify(pkg));
      // Not built: nothing to start.
      expect(core().startPlan(electronExe, platform)).toBe(null);
      const main = join(app, 'dist', 'main', 'main.js');
      writeFileSync(main, '');
      const workers = core().WORKERS.map((w) => join(app, 'dist', 'main', w));
      expect(core().startPlan(electronExe, platform)).toEqual({ file: electronExe, args: [app], cwd: app, main, workers });
      // Electron runs package.json's "main": anything but the build's entry is not the app.
      for (const other of ['evil.js', './dist/main/main.js', 'dist/main/../../evil.js', undefined]) {
        writeFileSync(join(app, 'package.json'), JSON.stringify({ ...pkg, main: other }));
        expect(core().startPlan(electronExe, platform), String(other)).toBe(null);
      }
      // Another package of that name is not the app.
      writeFileSync(join(app, 'package.json'), JSON.stringify({ ...pkg, name: 'something-else' }));
      expect(core().startPlan(electronExe, platform)).toBe(null);
      // A dist that is a junction or link to a folder elsewhere is not the checkout's build.
      writeFileSync(join(app, 'package.json'), JSON.stringify(pkg));
      const outside = join(root, 'outside');
      cpSync(join(app, 'dist'), outside, { recursive: true });
      rmSync(join(app, 'dist'), { recursive: true });
      symlinkSync(outside, join(app, 'dist'), 'junction');
      expect(core().startPlan(electronExe, platform)).toBe(null);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  /**
   * Electron's executable, or null when its binary isn't installed: an install that doesn't fetch it (the Linux machine's
   * test runs, after an `npm ci`) leaves the package without it, and requiring the package then throws.
   */
  const electronBinary = ((): string | null => {
    try {
      return require('electron') as unknown as string;
    } catch {
      return null;
    }
  })();

  it.runIf(electronBinary !== null)("under Electron's Node, as the packaged route and the Claude desktop app run the launcher, app.asar is hashed as the file it is", async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-asar-'));
    try {
      mkdirSync(join(dir, 'src'));
      writeFileSync(join(dir, 'src', 'main.js'), 'the app');
      const asar = join(dir, 'app.asar');
      const { createPackage } = require('@electron/asar') as { createPackage(src: string, dest: string): Promise<unknown> };
      await createPackage(join(dir, 'src'), asar);
      const electron = electronBinary!;
      const script = `const fs = require('node:fs'); const core = require(${JSON.stringify(join(SOURCE_DIR, 'drydock-mcp-app-core.cjs'))});
let plain; try { fs.closeSync(fs.openSync(${JSON.stringify(asar)}, 'r')); plain = 'opened'; } catch (e) { plain = e.code; }
console.log(JSON.stringify({ plain, hash: core.fileHash(${JSON.stringify(asar)}, process.platform), noAsar: process.noAsar ?? null }));`;
      const out = await new Promise<string>((resolve, reject) => {
        const c = spawn(electron, ['-e', script], { env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' } });
        let text = '';
        c.stdout.on('data', (b: Buffer) => (text += b.toString('utf8')));
        c.on('error', reject);
        c.on('close', () => resolve(text));
      });
      const said = JSON.parse(out.trim().split('\n').at(-1)!) as { plain: string; hash: string | null; noAsar: boolean | null };
      // Electron's own file calls don't open it as a file; the launcher's do, and leave the setting as it was.
      expect(said.plain).not.toBe('opened');
      expect(said.hash).toBe(sha(asar));
      expect(said.noAsar).not.toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('the executable is hashed through a handle kept open for the start: on Linux that handle is what starts, so a file put at its name afterwards is not', () => {
    const { holdIntact } = core();
    const dir = mkdtempSync(join(tmpdir(), 'drydock-held-'));
    try {
      const exe = join(dir, 'drydock');
      writeFileSync(exe, 'the recorded app');
      if (!onWindows) chmodSync(exe, 0o755);
      const plan = { file: exe, args: [], cwd: dir };
      expect(holdIntact(plan, { sha256: sha(process.execPath), mainSha256: null }, process.platform)).toBe(null);
      const held = holdIntact(plan, { sha256: sha(exe), mainSha256: null }, process.platform)!;
      try {
        if (process.platform === 'linux') {
          expect(held.file).toMatch(/^\/proc\/self\/fd\/\d+$/);
          // Swapped after the check: the name now leads to another file, the handle still to the one hashed.
          rmSync(exe);
          writeFileSync(exe, 'another program');
          expect(readFileSync(held.file, 'utf8')).toBe('the recorded app');
        } else {
          // Windows: Node can't start a program from a handle, so the start looks the name up again (a known limit).
          expect(held.file).toBe(exe);
        }
      } finally {
        held.close();
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("from a checkout the build's entry must be the one the app hashed at its last start, as the executable must", () => {
    const { intact } = core();
    const dir = mkdtempSync(join(tmpdir(), 'drydock-intact-'));
    try {
      const exe = join(dir, 'electron');
      const main = join(dir, 'main.js');
      writeFileSync(exe, 'electron');
      writeFileSync(main, 'the build');
      if (!onWindows) for (const f of [exe, main]) chmodSync(f, 0o755);
      const plan = { file: exe, args: [dir], cwd: dir, main };
      const rec = { exe, sha256: sha(exe), mainSha256: sha(main) };
      expect(intact(plan, rec, process.platform)).toBe(true);
      expect(intact(plan, { ...rec, mainSha256: null }, process.platform)).toBe(false);
      expect(intact(plan, { ...rec, sha256: sha(main) }, process.platform)).toBe(false);
      // The build changed since the app last started (an edit to the working tree, say): not started.
      writeFileSync(main, 'the build, edited');
      expect(intact(plan, rec, process.platform)).toBe(false);
      // A packaged app has no entry of its own to check.
      expect(intact({ file: exe, args: [], cwd: dir }, { ...rec, mainSha256: null }, process.platform)).toBe(true);
      // The workers beside the entry, which run with full Node, as well: one changed after the record is not started.
      writeFileSync(main, 'the build');
      const [doc, check] = core().WORKERS.map((w) => join(dir, w));
      writeFileSync(doc!, 'doc');
      writeFileSync(check!, 'check');
      const withWorkers = { ...plan, workers: [doc!, check!] };
      const recWorkers = { ...rec, workerSha256: { 'doc-worker.mjs': sha(doc), 'check-worker.mjs': sha(check) } };
      expect(intact(withWorkers, recWorkers, process.platform)).toBe(true);
      expect(intact(withWorkers, rec, process.platform)).toBe(false);
      writeFileSync(check!, 'check, edited');
      expect(intact(withWorkers, recWorkers, process.platform)).toBe(false);
      // Packaged: app.asar too.
      writeFileSync(check!, 'check');
      const asar = join(dir, 'app.asar');
      writeFileSync(asar, 'the app');
      const packaged = { file: exe, args: [], cwd: dir, asar, workers: [doc!, check!] };
      expect(intact(packaged, { ...recWorkers, mainSha256: null, asarSha256: sha(asar) }, process.platform)).toBe(true);
      expect(intact(packaged, { ...recWorkers, mainSha256: null, asarSha256: null }, process.platform)).toBe(false);
      const asarSha = sha(asar);
      appendFileSync(asar, ' ');
      expect(intact(packaged, { ...recWorkers, mainSha256: null, asarSha256: asarSha }, process.platform)).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
