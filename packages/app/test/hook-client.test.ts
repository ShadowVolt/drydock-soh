// SPDX-License-Identifier: MIT
// The request exchange with the library hook (Systems S1 Task 7, after the 12-07 library plan's Task 2): one request
// file per action, never sent again, withdrawn when untaken, and every file in the hook folder read as untrusted. The
// hook here is the fake one over a temporary folder; nothing touches the real game or a real hook folder.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { defaultHookFolder, hookFolderProblem, hookPath, HookClient, Withdrawn } from '../src/main/library/hook-client';
import { TEXT } from '../src/shared/text';
import { FakeClock, FakeHook } from './helpers/fake-hook';

let dir: string;
let clock: FakeClock;
let hook: FakeHook;
let client: HookClient;
let ids = 0;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'hook-client-'));
  clock = new FakeClock();
  hook = new FakeHook(dir, { status: () => ({ ready: true, busy: false }) });
  client = new HookClient({ dir, every: clock.every, newId: () => `dd-test-${++ids}` });
});
afterEach(() => {
  client.close();
  rmSync(dir, { recursive: true, force: true });
});

const png = (w: number, h: number): Uint8Array => api.render(api.newDesign('spacecraft', 'P'), { size: Math.max(w, h, 16), view: 'top', labels: false });

describe('the hook exchange', () => {
  it('a request is written whole and its result is read', async () => {
    const p = client.send('status');
    expect(readdirSync(join(dir, 'requests'))).toEqual([`${p.id}.json`]); // no .tmp left
    hook.step();
    await clock.tick(250);
    const r = await p.result;
    expect(r).toMatchObject({ id: p.id, ok: true, ready: true });
    expect(hook.seen.map((s) => s.op)).toEqual(['status']);
    expect(hook.seen[0]!.req).toEqual({ op: 'status' });
    expect(clock.running).toBe(0);
  });

  it('nothing is resent while the hook is silent', async () => {
    hook.script.status = () => 'leave';
    const p = client.send('status');
    let settled = false;
    void p.result.then(() => (settled = true), () => (settled = true));
    for (let i = 0; i < 100; i++) {
      hook.step();
      await clock.tick(250);
    }
    expect(settled).toBe(false);
    expect(hook.waiting()).toEqual([`${p.id}.json`]);
    hook.script.status = () => ({ ready: true });
    hook.step();
    await clock.tick(250);
    await p.result;
    expect(hook.seen).toHaveLength(1);
  });

  it('withdrawing an untaken request removes it, and the hook never sees it', async () => {
    hook.script.status = () => 'leave';
    const p = client.send('status');
    hook.step();
    expect(p.withdraw()).toBe('withdrawn');
    await expect(p.result).rejects.toBeInstanceOf(Withdrawn);
    hook.script.status = () => ({ ready: true });
    hook.step();
    expect(hook.seen).toEqual([]);
    expect(hook.waiting()).toEqual([]);
    expect(clock.running).toBe(0);
  });

  it('withdrawing a taken request says so, and a late answer is dropped and cleaned', async () => {
    hook.script.finalize = () => 'take';
    const p = client.send('finalize', { mode: 'anywhere', file: 'C:/x/a.final.SoH', thumbnail: 'C:/x/t.png' });
    hook.step();
    expect(p.withdraw()).toBe('taken');
    await expect(p.result).rejects.toBeInstanceOf(Withdrawn);
    hook.answer(p.id, { op: 'finalize', passed: true, saveCalled: true });
    hook.files({ [`${p.id}.png`]: png(8, 8) });
    await clock.tick(250);
    expect(hook.results()).toEqual([]);
    expect(clock.running).toBe(0);
  });

  it('an expired answer comes back as the hook wrote it', async () => {
    hook.script.status = () => ({ ok: false, expired: true, error: 'This request was written before the client started.' });
    const p = client.send('status');
    hook.step();
    await clock.tick(250);
    expect(await p.result).toMatchObject({ ok: false, expired: true });
  });

  it('hook paths are drive-letter paths with forward slashes', () => {
    expect(hookPath('C:\\Ships\\My Ship.SoH')).toBe('C:/Ships/My Ship.SoH');
    expect(hookPath('d:/Ships/Ünïcödé ship.final.SoH')).toBe('d:/Ships/Ünïcödé ship.final.SoH');
    for (const bad of ['Ships\\a.SoH', '\\\\server\\share\\a.SoH', '//server/share/a.SoH', '\\\\?\\C:\\a.SoH', '/tmp/a.SoH', 'C:a.SoH', 'C:/a\u0000.SoH']) {
      expect(() => hookPath(bad), bad).toThrow();
    }
  });

  it('the hook folder must be a local folder that exists, on Windows', () => {
    expect(hookFolderProblem('C:/x', 'linux', () => true)).toBe(TEXT.library.linux);
    expect(hookFolderProblem('\\\\nas\\hook', 'win32', () => true)).toBe(TEXT.library.notLocal('\\\\nas\\hook'));
    expect(hookFolderProblem('C:/x', 'win32', () => false)).toBe(TEXT.library.folderMissing('C:/x'));
    expect(hookFolderProblem('C:/x', 'win32', () => true)).toBeNull();
    expect(defaultHookFolder({ LOCALAPPDATA: 'C:\\Users\\someone\\AppData\\Local' })).toBe('C:\\Users\\someone\\AppData\\Local\\Drydock\\library-hook');
    expect(defaultHookFolder({})).toBeNull();
  });

  it('a picture name with a path in it is refused', () => {
    hook.files({ 'dd-test-1-7.png': png(64, 64) });
    writeFileSync(join(dir, 'settings.png'), png(8, 8));
    expect(client.readPicture('dd-test-1-7.png')).not.toBeNull();
    for (const bad of ['../settings.png', '..\\settings.png', 'C:/x.png', 'sub/a.png', 'a.png:stream', '.png', 'a.PNG.exe', 'a.png ', 7, null]) {
      expect(client.readPicture(bad), String(bad)).toBeNull();
    }
  });

  it('a picture must be a small PNG, at most 256 px a side and 1 MB', () => {
    hook.files({ 'big.png': png(300, 300), 'text.png': 'not a png', 'ok.png': png(256, 256) });
    expect(client.readPicture('big.png')).toBeNull();
    expect(client.readPicture('text.png')).toBeNull();
    expect(client.readPicture('ok.png')).not.toBeNull();
    const tiny = new HookClient({ dir, every: clock.every, maxPictureBytes: 100 });
    expect(tiny.readPicture('ok.png')).toBeNull();
  });

  it('a huge, broken or linked result ends in one sentence', async (ctx) => {
    const small = new HookClient({ dir, every: clock.every, newId: () => `dd-small-${++ids}`, maxResultBytes: 1000 });
    hook.script.status = () => 'take';
    // Huge: past the limit, refused without being parsed.
    const huge = small.send('status');
    hook.step();
    hook.raw(huge.id, JSON.stringify({ id: huge.id, ok: true, pad: 'x'.repeat(2000) }));
    await clock.tick(250);
    expect(await huge.result).toMatchObject({ ok: false, error: TEXT.library.resultRefused });
    // Broken: read again at each tick, three times, then unreadable.
    const broken = small.send('status');
    hook.step();
    hook.raw(broken.id, '{ "id": "half');
    await clock.tick(500);
    let done = false;
    void broken.result.then(() => (done = true));
    await clock.tick(0);
    expect(done).toBe(false);
    await clock.tick(250);
    expect(await broken.result).toMatchObject({ ok: false, error: TEXT.library.resultUnreadable });
    // Not this request's: another id, or not an object.
    const other = small.send('status');
    hook.step();
    hook.raw(other.id, JSON.stringify({ id: 'someone-else', ok: true }));
    await clock.tick(250);
    expect(await other.result).toMatchObject({ ok: false, error: TEXT.library.resultRefused });
    // A folder in the result's place.
    const folder = small.send('status');
    hook.step();
    mkdirSync(join(dir, 'results', `${folder.id}.json`));
    await clock.tick(250);
    expect(await folder.result).toMatchObject({ ok: false, error: TEXT.library.resultRefused });
    // A link in the result's place is never followed.
    const linked = small.send('status');
    hook.step();
    const elsewhere = join(dir, 'elsewhere.json');
    writeFileSync(elsewhere, JSON.stringify({ id: linked.id, ok: true, passed: true, saveCalled: true }));
    try {
      symlinkSync(elsewhere, join(dir, 'results', `${linked.id}.json`), 'file');
    } catch {
      small.close();
      ctx.skip(); // this system won't make a link here
      return;
    }
    await clock.tick(250);
    expect(await linked.result).toMatchObject({ ok: false, error: TEXT.library.resultRefused });
    small.close();
  });

  it('a link in place of the requests folder is refused, and nothing is written', (ctx) => {
    const other = mkdtempSync(join(tmpdir(), 'hook-elsewhere-'));
    const d2 = mkdtempSync(join(tmpdir(), 'hook-linked-'));
    try {
      try {
        symlinkSync(other, join(d2, 'requests'), 'junction');
      } catch {
        ctx.skip();
        return;
      }
      const c2 = new HookClient({ dir: d2, every: clock.every });
      expect(() => c2.send('status')).toThrow(TEXT.library.couldntSend(TEXT.library.folderLink(join(d2, 'requests'))));
      expect(readdirSync(other)).toEqual([]);
    } finally {
      rmSync(d2, { recursive: true, force: true });
      rmSync(other, { recursive: true, force: true });
    }
  });

  it('a link in place of the results folder is never followed', async (ctx) => {
    const other = mkdtempSync(join(tmpdir(), 'hook-results-elsewhere-'));
    const d2 = mkdtempSync(join(tmpdir(), 'hook-linked-results-'));
    try {
      try {
        symlinkSync(other, join(d2, 'results'), 'junction');
      } catch {
        ctx.skip();
        return;
      }
      const c2 = new HookClient({ dir: d2, every: clock.every, newId: () => 'dd-linked-1' });
      writeFileSync(join(other, 'dd-linked-1.json'), JSON.stringify({ id: 'dd-linked-1', ok: true, passed: true }));
      writeFileSync(join(other, 'dd-linked-1.png'), png(16, 16));
      const p = c2.send('status');
      await clock.tick(250);
      expect(await p.result).toMatchObject({ ok: false, error: TEXT.library.resultRefused });
      expect(c2.readPicture('dd-linked-1.png')).toBeNull();
      c2.clean('dd-linked-1');
      expect(readdirSync(other).sort()).toEqual(['dd-linked-1.json', 'dd-linked-1.png']);
      c2.close();
    } finally {
      rmSync(d2, { recursive: true, force: true });
      rmSync(other, { recursive: true, force: true });
    }
  });

  it('clean removes only the files named for the id', async () => {
    hook.files({ 'dd-test-9.json': '{}', 'dd-test-9.png': png(4, 4), 'dd-test-9-12.png': png(4, 4), 'dd-test-90.json': '{}', 'other.png': png(4, 4) });
    client.clean('dd-test-9');
    expect(hook.results()).toEqual(['dd-test-90.json', 'other.png']);
    client.clean('../x');
    expect(hook.results()).toEqual(['dd-test-90.json', 'other.png']);
  });

  it('a new client removes its own results a day old or more, and nothing else', () => {
    hook.files({
      'dd-lm3k9x-a1b2c3.json': '{}', // a late answer of an earlier session
      'dd-lm3k9x-a1b2c3-12.png': png(4, 4),
      'dd-lm3k9y-d4e5f6.json': '{}', // today's
      'other-old.json': '{}', // not Drydock's
      'dd-test-5.json': '{}', // not a name Drydock makes
    });
    const day = Date.now() / 1000 - 25 * 3600;
    for (const n of ['dd-lm3k9x-a1b2c3.json', 'dd-lm3k9x-a1b2c3-12.png', 'other-old.json', 'dd-test-5.json']) utimesSync(join(dir, 'results', n), day, day);
    const c2 = new HookClient({ dir, every: clock.every });
    expect(hook.results().sort()).toEqual(['dd-lm3k9y-d4e5f6.json', 'dd-test-5.json', 'other-old.json']);
    c2.close();
  });
});
