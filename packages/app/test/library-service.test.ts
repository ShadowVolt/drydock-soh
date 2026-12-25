// SPDX-License-Identifier: MIT
// The library actions in main (Systems S1 Task 7, after the 12-07 library plan's Task 5, with this plan's changes):
// the save sends the final copy only, stamped with its own hash; one request per press; waits end by Cancel, by the
// game going quiet, or by the answer, never by sending again. Over the fake hook and a temporary folder.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { hashBytes } from '../src/main/file-guard';
import { HookClient } from '../src/main/library/hook-client';
import { LibraryService, type LibraryServiceOptions } from '../src/main/library/service';
import { QUIET_LIMIT_MS, STATUS_EVERY_MS } from '../src/main/library/status';
import { DEFAULT_SETTINGS } from '../src/shared/ipc';
import type { LibraryOutcome, LibraryStatus } from '../src/shared/library';
import type { TabId } from '../src/main/tabs';
import { TEXT } from '../src/shared/text';
import { FakeClock, FakeHook, flush } from './helpers/fake-hook';

const T1 = 1 as TabId;
const T2 = 2 as TabId;
let root: string;
let hookDir: string;
let ships: string;
let clock: FakeClock;
let hook: FakeHook;
let said: [TabId, string][];
let opened: string[];
let thumbs: { camera: unknown }[];
let dirty: boolean;
let finalOf: string | null;
let service: LibraryService;
let statuses: LibraryStatus[];

/** The design file's hash the final copy's record names; the fake worker's picture is of that saved design unless a case says not. */
const SOURCE = 'a'.repeat(64);
const camera = { eye: [60, -80, 40] as [number, number, number], target: [0, 0, 0] as [number, number, number], up: [0, 0, 1] as [number, number, number], fovDeg: 40, orthoHeight: null };
const picture = api.render(api.newDesign('spacecraft', 'P'), { size: 64, view: 'top', labels: false });
const ready = (o: Record<string, unknown> = {}) => ({ ready: true, build: { label: '2.0.9.1', md5: 'e101e5507cedcdeba8b73f8fd502c2ca', known: true }, runMode: 2, inGame: true, inDesigner: false, busy: false, ...o });
const onWindows = process.platform === 'win32';

/** The tEXt chunks of a PNG, as { keyword: text }. */
function pngTexts(png: Uint8Array): Record<string, string> {
  const out: Record<string, string> = {};
  const dv = new DataView(png.buffer, png.byteOffset, png.byteLength);
  for (let at = 8; at + 12 <= png.length; ) {
    const n = dv.getUint32(at);
    if (String.fromCharCode(...png.subarray(at + 4, at + 8)) === 'tEXt') {
      const body = png.subarray(at + 8, at + 8 + n), z = body.indexOf(0);
      out[String.fromCharCode(...body.subarray(0, z))] = String.fromCharCode(...body.subarray(z + 1));
    }
    at += 12 + n;
  }
  return out;
}

function make(o: Partial<LibraryServiceOptions> = {}): LibraryService {
  return new LibraryService({
    platform: 'win32',
    settings: { read: () => ({ ...DEFAULT_SETTINGS, libraryHookDir: hookDir }) },
    every: clock.every,
    now: () => clock.now,
    thumbDir: join(root, 'userData', 'library'),
    pathOf: () => join(ships, 'Runner.SoH'),
    dirty: () => dirty,
    // The record names the copy on disk as it is now, unless a case changes the copy after this answer.
    finalCopy: async () => (finalOf === null ? null : { path: finalOf, final: hashBytes(readFileSync(finalOf)), source: SOURCE }),
    thumbnail: async (_tab, cam) => {
      thumbs.push({ camera: cam ?? null });
      return { png: picture, seq: thumbs.length, camera: (cam as typeof camera | undefined) ?? camera, source: SOURCE };
    },
    pickExport: async () => ({ path: join(ships, 'From the library.SoH'), replace: false }),
    openTab: (p) => opened.push(p),
    statusChanged: (s) => statuses.push(s),
    said: (tab, text) => said.push([tab, text]),
    ...(onWindows ? {} : { toPath: (p: string) => p }),
    ...o,
  });
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'library-service-'));
  hookDir = join(root, 'hook');
  ships = join(root, 'ships');
  mkdirSync(ships);
  writeFileSync(join(ships, 'Runner.SoH'), 'the design');
  writeFileSync(join(ships, 'Runner.final.SoH'), 'the final copy');
  finalOf = join(ships, 'Runner.final.SoH');
  dirty = false;
  clock = new FakeClock();
  hook = new FakeHook(hookDir, { status: () => ready() });
  said = [];
  opened = [];
  thumbs = [];
  statuses = [];
  service = make();
});
afterEach(() => {
  service.quit();
  rmSync(root, { recursive: true, force: true });
});

/** Runs the clock, the hook answering what it finds every 250 ms, until `p` settles (at most `ms`). */
async function drive<T>(p: Promise<T>, ms = 60_000): Promise<T> {
  let done = false;
  let value!: T;
  void p.then((v) => {
    done = true;
    value = v;
  });
  for (let t = 0; t < ms && !done; t += 250) {
    hook.step();
    await clock.tick(250);
  }
  await flush();
  if (!done) throw new Error(`still waiting after ${ms} ms`);
  return value;
}

/** Runs the clock `ms` with the hook answering, the promise left waiting. */
async function run(ms: number): Promise<void> {
  for (let t = 0; t < ms; t += 250) {
    hook.step();
    await clock.tick(250);
  }
}

const ops = (): string[] => hook.seen.map((s) => s.op);
const finalizes = () => hook.seen.filter((s) => s.op === 'finalize');

describe('saving to the library', () => {
  it('a save sends one finalize, from anywhere, with a thumbnail stamped with the final copy\'s hash', async () => {
    let stamped: Record<string, string> | null = null;
    hook.script.finalize = (req) => {
      stamped = pngTexts(new Uint8Array(readFileSync(String(req.thumbnail))));
      return { passed: true, sizeOk: true, saveCalled: true, runMode: 2, designName: 'Runner', messages: '<p>Hull ok</p>', thumbnail: { origin: 'this file' } };
    };
    await service.preview(T1);
    const o = await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(o).toEqual({ kind: 'done', text: TEXT.library.sent('Runner'), lines: ['Hull ok', TEXT.library.origin.thisFile] });
    expect(ops()).toEqual(['status', 'finalize']);
    const req = finalizes()[0]!.req;
    expect(req.mode).toBe('anywhere');
    const want = onWindows ? join(ships, 'Runner.final.SoH').replace(/\\/g, '/') : join(ships, 'Runner.final.SoH');
    expect(req.file).toBe(want);
    expect(req.timeoutMs).toBeUndefined();
    // The stamp is the final copy's hash, never the design's.
    expect(stamped).toEqual({ [api.LIBRARY_HASH_KEY]: hashBytes(readFileSync(join(ships, 'Runner.final.SoH'))) });
    // Nothing left behind: no thumbnail, no result files.
    expect(readdirSync(join(root, 'userData', 'library'))).toEqual([]);
    expect(hook.results()).toEqual([]);
  });

  it('save without a current final copy sends nothing', async () => {
    finalOf = null;
    const o = await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(o).toEqual({ kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] });
    expect(finalizes()).toEqual([]);
    // Unsaved changes, or no file at all: the same, and not even a status is asked.
    hook.seen.length = 0;
    dirty = true;
    expect((await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }))).kind).toBe('needsFinalize');
    dirty = false;
    const s2 = make({ pathOf: () => null });
    expect((await drive(s2.save(T1, { mode: 'anywhere', gamePicture: false }))).kind).toBe('needsFinalize');
    expect(hook.seen).toEqual([]);
    s2.quit();
  });

  it('the stamp is the final copy\'s hash as read just before the request', async () => {
    let stamp = '';
    hook.script.finalize = (req) => {
      stamp = pngTexts(new Uint8Array(readFileSync(String(req.thumbnail))))[api.LIBRARY_HASH_KEY]!;
      return { passed: true, sizeOk: true, saveCalled: true };
    };
    writeFileSync(join(ships, 'Runner.final.SoH'), 'a newer final copy');
    await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(stamp).toBe(hashBytes(new TextEncoder().encode('a newer final copy')));
  });

  it('a final copy changed while the thumbnail renders is not sent, and nothing is stamped', async () => {
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    const s2 = make({
      thumbnail: async (_tab, cam) => {
        // Something else writes the copy between the record's check and the read for the stamp.
        writeFileSync(join(ships, 'Runner.final.SoH'), 'bytes Finalize never wrote');
        return { png: picture, seq: 1, camera: (cam as typeof camera | undefined) ?? camera, source: SOURCE };
      },
    });
    const o = await drive(s2.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(o).toEqual({ kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] });
    expect(finalizes()).toEqual([]);
    expect(hook.waiting()).toEqual([]);
    const thumbsLeft = join(root, 'userData', 'library');
    expect(existsSync(thumbsLeft) ? readdirSync(thumbsLeft) : []).toEqual([]);
    s2.quit();
  });

  it('an edit made after Send is never drawn into the picture: unsaved, or saved since, nothing is sent', async () => {
    // Final review I1: the wait for a fresh status can take seconds; an edit in it is drawn by the worker. Its answer
    // names the saved file the drawn design is (null for an unsaved edit), and it must be the copy's source.
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    for (const source of [null, 'b'.repeat(64)]) {
      const s2 = make({ thumbnail: async (_t, cam) => ({ png: picture, seq: 2, camera: (cam as typeof camera | undefined) ?? camera, source }) });
      const o = await drive(s2.save(T1, { mode: 'anywhere', gamePicture: false }));
      expect(o, String(source)).toEqual({ kind: 'needsFinalize', text: TEXT.library.changedWhileDrawn, lines: [] });
      expect(finalizes()).toEqual([]);
      expect(hook.waiting()).toEqual([]);
      const thumbsLeft = join(root, 'userData', 'library');
      expect(existsSync(thumbsLeft) ? readdirSync(thumbsLeft) : []).toEqual([]);
      s2.quit();
    }
  });

  it('an edit made while the record is read stops the save before any picture is drawn', async () => {
    // The re-check after finalCopy (service.ts save): the design got unsaved changes during the record's read.
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    const s2 = make({
      finalCopy: async () => {
        dirty = true;
        return { path: finalOf!, final: hashBytes(readFileSync(finalOf!)), source: SOURCE };
      },
    });
    const o = await drive(s2.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(o).toEqual({ kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] });
    expect(finalizes()).toEqual([]);
    expect(thumbs).toEqual([]);
    s2.quit();
  });

  it('the picture is drawn again from the preview\'s camera at Send', async () => {
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    const top = { ...camera, eye: [0, 0, 99] as [number, number, number] };
    const s2 = make({ thumbnail: async (_t, cam) => { thumbs.push({ camera: cam ?? null }); return { png: picture, seq: 0, camera: (cam as typeof camera | undefined) ?? top, source: SOURCE }; } });
    await s2.preview(T1);
    await drive(s2.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(thumbs).toEqual([{ camera: null }, { camera: top }]);
    s2.quit();
  });

  it('designer mode with the game\'s picture sends no thumbnail', async () => {
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    await drive(service.save(T1, { mode: 'designer', gamePicture: true }));
    const req = finalizes()[0]!.req;
    expect(req).not.toHaveProperty('thumbnail');
    expect(req.mode).toBe('designer');
    expect(req.timeoutMs).toBe(120_000);
    expect(thumbs).toEqual([]);
  });

  it('nothing is sent when the client is not running, or the path is on a share', async () => {
    hook.script.status = () => 'leave';
    expect(await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }))).toEqual({ kind: 'refused', text: TEXT.library.notRunning, lines: [] });
    expect(hook.waiting()).toEqual([]); // the status was withdrawn
    hook.script.status = () => ready();
    const shared = make({ finalCopy: async () => ({ path: '\\\\nas\\share\\Runner.final.SoH', final: '0'.repeat(64), source: SOURCE }), toPath: undefined, exists: () => true, settings: { read: () => ({ ...DEFAULT_SETTINGS, libraryHookDir: 'C:/hook' }) }, client: () => new HookClient({ dir: hookDir, every: clock.every }) });
    const o = await drive(shared.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(o).toEqual({ kind: 'refused', text: TEXT.library.notLocal('\\\\nas\\share\\Runner.final.SoH'), lines: [] });
    expect(finalizes()).toEqual([]);
    shared.quit();
  });

  it('an unknown client build names the build and sends nothing', async () => {
    hook.script.status = () => ({ ready: false, build: { label: '', md5: '0123456789abcdef0123456789abcdef', known: false }, refusal: 'unknown build' });
    const o = await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }));
    expect(o).toEqual({ kind: 'refused', text: TEXT.library.unknownBuild('0123456789abcdef0123456789abcdef'), lines: [] });
    expect(ops()).toEqual(['status']);
  });

  it('a second action while one waits is refused, not queued', async () => {
    hook.script.finalize = () => 'take';
    const first = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    expect(await drive(service.list(T2, false))).toMatchObject({ designs: [], text: TEXT.library.oneAtATime });
    expect(await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }))).toMatchObject({ kind: 'refused', text: TEXT.library.oneAtATime });
    expect(finalizes()).toHaveLength(1);
    expect(ops()).not.toContain('library');
    expect(service.cancel(T1)).toBe(TEXT.library.stillWithGame);
    expect((await drive(first)).kind).toBe('stopped');
  });

  it('cancel withdraws an untaken request; a taken one is left to the game', async () => {
    hook.script.finalize = () => 'leave';
    const p = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    expect(hook.waiting()).toHaveLength(1);
    expect(service.cancel(T2)).toBe(''); // another tab's Cancel does nothing here
    expect(service.cancel(T1)).toBe(TEXT.library.withdrawn);
    expect(await drive(p)).toEqual({ kind: 'stopped', text: TEXT.library.withdrawn, lines: [] });
    expect(hook.waiting()).toEqual([]);
    hook.script.finalize = () => ({ passed: true });
    await run(5000);
    expect(finalizes()).toEqual([]); // the hook never saw it
    // Taken: the late answer is removed when it comes, and changes nothing.
    hook.script.finalize = () => 'take';
    const q = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    expect(service.cancel(T1)).toBe(TEXT.library.stillWithGame);
    expect((await drive(q)).text).toBe(TEXT.library.stillWithGame);
    hook.answer(finalizes()[0]!.id, { passed: true, saveCalled: true });
    await run(500);
    expect(hook.results()).toEqual([]);
  });

  it('the game going quiet mid-save is said, and 30 s of it ends the wait', async () => {
    hook.script.finalize = () => 'take';
    const p = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    hook.script.status = () => 'leave';
    let outcome: LibraryOutcome | null = null;
    void p.then((o) => (outcome = o));
    await run(STATUS_EVERY_MS + 4000);
    expect(said.map(([, t]) => t)).toContain(TEXT.library.notAnswering);
    expect(outcome).toBeNull();
    await run(QUIET_LIMIT_MS);
    await flush();
    expect(outcome).toEqual({ kind: 'stopped', text: TEXT.library.gameStopped, lines: [] });
    expect(finalizes()).toHaveLength(1);
    // A late answer is cleaned and changes nothing.
    hook.answer(finalizes()[0]!.id, { passed: true, saveCalled: true });
    await run(500);
    expect(hook.results()).toEqual([]);
  });

  it('a busy status while the save window is up keeps the wait going and says so', async () => {
    hook.script.finalize = () => 'take';
    const p = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    hook.script.status = () => ready({ busy: true, waiting: 'a library request is running' });
    let outcome: LibraryOutcome | null = null;
    void p.then((o) => (outcome = o));
    await run(120_000);
    expect(outcome).toBeNull();
    expect(said.map(([, t]) => t)).toContain(TEXT.library.waitingForYou);
    expect(finalizes()).toHaveLength(1);
    expect(ops().filter((o) => o === 'status').length).toBeLessThanOrEqual(14);
    service.cancel(T1);
    await drive(p);
  });

  it('a dialog open in the game shows the hook\'s reason and the wait goes on', async () => {
    hook.script.finalize = () => 'leave';
    hook.script.status = () => ready({ waiting: 'the game has a dialog open or is in the middle of a step' });
    const p = service.save(T1, { mode: 'anywhere', gamePicture: false });
    let outcome: LibraryOutcome | null = null;
    void p.then((o) => (outcome = o));
    await run(STATUS_EVERY_MS * 2 + 1000);
    expect(said.map(([, t]) => t)).toContain(TEXT.library.waitingFor('the game has a dialog open or is in the middle of a step'));
    await run(60_000);
    expect(outcome).toBeNull();
    expect(service.cancel(T1)).toBe(TEXT.library.withdrawn);
    await drive(p);
  });

  it('with an older hook the wait never ends by itself', async () => {
    const old = () => {
      const r = ready();
      delete (r as Record<string, unknown>).busy;
      return r;
    };
    hook.script.status = old;
    hook.script.finalize = () => 'take';
    const notes: string[] = [];
    const s2 = make({ note: (t) => notes.push(t) });
    const p = s2.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    hook.script.status = () => 'leave';
    let outcome: LibraryOutcome | null = null;
    void p.then((o) => (outcome = o));
    await run(120_000);
    expect(outcome).toBeNull();
    expect(said.map(([, t]) => t)).toContain(TEXT.library.oldHookWait);
    // The statuses it can't answer don't make the box say a wait that never ends will end in 30 s.
    expect(said.map(([, t]) => t)).not.toContain(TEXT.library.notAnswering);
    expect(said.at(-1)![1]).toBe(TEXT.library.oldHookWait);
    expect(notes).toEqual([TEXT.library.oldHook]);
    expect(s2.cancel(T1)).toBe(TEXT.library.stillWithGame);
    expect((await drive(p)).kind).toBe('stopped');
    s2.quit();
  });

  it('a huge, broken or linked result ends in one sentence', async () => {
    hook.script.finalize = () => 'take';
    const p = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    hook.raw(finalizes()[0]!.id, '{ not json at all');
    const o = await drive(p);
    expect(o).toEqual({ kind: 'notDone', text: TEXT.library.resultUnreadable, lines: [] });
  });
});

describe('the library list', () => {
  it('an empty first list, then the hook\'s own second ask, then the list', async () => {
    let n = 0;
    hook.script.library = (_req, id) => {
      n += 1;
      if (n === 1) return { ok: false, error: 'No list came.', oneMoreAllowed: true };
      hook.files({ [`${id}-7.png`]: picture, [`${id}-8.png`]: 'not a png' });
      return { mayBeIncomplete: true, designs: [{ id: 7, name: 'Runner', stateName: 'Final', architect: 'Me', thumbnail: `${id}-7.png` }, { id: 8, name: 'Other', stateName: 'Edit', architect: 'Me', thumbnail: `${id}-8.png` }] };
    };
    expect(await drive(service.list(T1, false))).toEqual({ designs: [], text: TEXT.library.loadingStarted, nextIsRefresh: false });
    const v = await drive(service.list(T1, false));
    expect(v.designs.map((d) => [d.name, d.thumbnail === null])).toEqual([['Runner', false], ['Other', true]]);
    expect(v.text).toBe(TEXT.library.incomplete);
    expect(hook.seen.filter((s) => s.op === 'library').map((s) => s.req)).toEqual([{ op: 'library' }, { op: 'library' }]);
    expect(hook.results()).toEqual([]); // the pictures were read and their files removed
    expect(service.lastList()).toEqual(v);
  });

  it('refresh is sent only when the caller asks', async () => {
    hook.script.library = () => ({ ok: false, error: 'The list is empty.', oneMoreAllowed: false });
    const v = await drive(service.list(T1, false));
    expect(v.nextIsRefresh).toBe(true);
    await drive(service.list(T1, true));
    expect(hook.seen.filter((s) => s.op === 'library').map((s) => s.req.refresh ?? null)).toEqual([null, true]);
  });

  it('a picture name with a path in it is refused', async () => {
    writeFileSync(join(hookDir, 'secret.png'), picture);
    hook.script.library = () => ({ mayBeIncomplete: false, designs: [{ id: 1, name: 'A', thumbnail: '../secret.png' }, { id: 2, name: 'B', thumbnail: `${hookDir}/secret.png` }] });
    const v = await drive(service.list(T1, false));
    expect(v.designs.map((d) => d.thumbnail)).toEqual([null, null]);
  });
});

describe('open from the library and media save', () => {
  it('media save and open from library need a studio', async () => {
    expect(await drive(service.mediaSave(T1))).toEqual({ kind: 'refused', text: TEXT.library.needsStudio, lines: [] });
    expect(await drive(service.openFromLibrary(T1))).toEqual({ kind: 'refused', text: TEXT.library.needsStudio, lines: [] });
    expect(ops()).toEqual(['status']);
  });

  it('media save sends one request and says the server\'s answer', async () => {
    hook.script.status = () => ready({ inDesigner: true });
    hook.script['media-save'] = () => ({ sent: true, serverOutcome: 'alreadyStored' });
    expect(await drive(service.mediaSave(T1))).toEqual({ kind: 'notDone', text: TEXT.library.media.alreadyStored, lines: [] });
    expect(said.map(([, t]) => t)).toContain(TEXT.library.mediaInGame);
    expect(ops()).toEqual(['status', 'media-save']);
  });

  it('open from library writes a new file and opens it; replacing goes through a fresh name and a rename', async () => {
    hook.script.status = () => ready({ inDesigner: true });
    // The hook writes the file named, as its library-export does (to a new file only).
    hook.script['library-export'] = (req) => {
      const f = String(req.file);
      if (existsSync(f)) return { written: false, error: 'exists' };
      writeFileSync(f, 'from the library');
      return { written: true, fileDesignName: 'Runner', file: 'C:/Windows/elsewhere.SoH' };
    };
    const o = await drive(service.openFromLibrary(T1));
    expect(o).toEqual({ kind: 'done', text: TEXT.library.wrote('From the library.SoH'), lines: [] });
    expect(opened).toEqual([join(ships, 'From the library.SoH')]);
    expect(said.map(([, t]) => t)).toContain(TEXT.library.pickInGame);
    // Replace: the target holds X; the hook writes a fresh name, which is renamed over it once written.
    writeFileSync(join(ships, 'Target.SoH'), 'X');
    const s2 = make({ pickExport: async () => ({ path: join(ships, 'Target.SoH'), replace: true }) });
    const r = await drive(s2.openFromLibrary(T1));
    expect(r.kind).toBe('done');
    const sent = String(hook.seen.filter((s) => s.op === 'library-export')[1]!.req.file);
    expect(sent).not.toBe(onWindows ? join(ships, 'Target.SoH').replace(/\\/g, '/') : join(ships, 'Target.SoH'));
    expect(sent).toMatch(/Target \(from library [0-9a-f]{6}\)\.SoH$/);
    expect(readFileSync(join(ships, 'Target.SoH'), 'utf8')).toBe('from the library');
    expect(readdirSync(ships).sort()).toEqual(['From the library.SoH', 'Runner.SoH', 'Runner.final.SoH', 'Target.SoH']);
    expect(opened).toEqual([join(ships, 'From the library.SoH'), join(ships, 'Target.SoH')]);
    s2.quit();
  });

  it('an open that the game didn\'t write leaves the existing file untouched and opens nothing', async () => {
    hook.script.status = () => ready({ inDesigner: true });
    hook.script['library-export'] = () => ({ cancelled: true, note: 'You closed the Open from Library window.' });
    writeFileSync(join(ships, 'Target.SoH'), 'X');
    const s2 = make({ pickExport: async () => ({ path: join(ships, 'Target.SoH'), replace: true }) });
    const r = await drive(s2.openFromLibrary(T1));
    expect(r).toEqual({ kind: 'notDone', text: TEXT.library.notSaved('You closed the Open from Library window.'), lines: [] });
    expect(readFileSync(join(ships, 'Target.SoH'), 'utf8')).toBe('X');
    expect(opened).toEqual([]);
    s2.quit();
  });

  it('quitting withdraws an untaken request', async () => {
    hook.script.finalize = () => 'leave';
    const p = service.save(T1, { mode: 'anywhere', gamePicture: false });
    await run(1000);
    expect(hook.waiting()).toHaveLength(1);
    service.quit();
    await flush();
    expect(hook.waiting()).toEqual([]);
    expect((await p).text).toBe(TEXT.library.withdrawn);
  });

  it('off Windows every action says the hook runs on Windows for now, and no client is made', async () => {
    let made = 0;
    const linux = make({ platform: 'linux', client: (dir) => { made += 1; return new HookClient({ dir, every: clock.every }); } });
    for (const o of [await drive(linux.save(T1, { mode: 'anywhere', gamePicture: false })), await drive(linux.mediaSave(T1)), await drive(linux.openFromLibrary(T1))]) {
      expect(o).toEqual({ kind: 'refused', text: TEXT.library.linux, lines: [] });
    }
    expect((await drive(linux.list(T1, false))).text).toBe(TEXT.library.linux);
    linux.want(T1, 'panel', true);
    expect(linux.poller.status).toEqual({ kind: 'unavailable', text: TEXT.library.linux });
    linux.want(T1, 'panel', false);
    expect(made).toBe(0);
    expect(hook.seen).toEqual([]);
  });

  it('each scripted run leaves exactly one request per press', async () => {
    hook.script.status = () => ready({ inDesigner: true });
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    hook.script.library = () => ({ mayBeIncomplete: false, designs: [] });
    hook.script['media-save'] = () => ({ sent: true, serverOutcome: 'saved' });
    await drive(service.save(T1, { mode: 'anywhere', gamePicture: false }));
    await drive(service.list(T1, false));
    await drive(service.mediaSave(T1));
    await run(STATUS_EVERY_MS * 6); // nobody wants status now: nothing more goes out
    expect(ops().filter((o) => o !== 'status')).toEqual(['finalize', 'library', 'media-save']);
    // Each press asked status at most once, as none was fresh.
    expect(ops().filter((o) => o === 'status').length).toBeLessThanOrEqual(3);
    expect(hook.waiting()).toEqual([]);
  });
});

describe('a tab that closes, and quitting', () => {
  const statusCount = (): number => ops().filter((o) => o === 'status').length;
  /** A thumbnail render that ends when the test says. */
  function heldThumbnail(): { o: Partial<LibraryServiceOptions>; started: () => boolean; release: () => void } {
    let release!: () => void;
    let started = false;
    const gate = new Promise<void>((r) => (release = r));
    return {
      started: () => started,
      release: () => release(),
      o: {
        thumbnail: async (_tab, cam) => {
          started = true;
          await gate;
          return { png: picture, seq: 1, camera: (cam as typeof camera | undefined) ?? camera, source: SOURCE };
        },
      },
    };
  }

  it('a closed tab\'s untaken request is withdrawn, the slot is free for another tab, and its status asking stops', async () => {
    hook.script.status = () => ready({ inDesigner: true, waiting: 'the game has a dialog open or is in the middle of a step' });
    hook.script['library-export'] = () => 'leave';
    hook.script['media-save'] = () => ({ sent: true, serverOutcome: 'saved' });
    service.want(T1, 'panel', true);
    service.want(T1, 'box', true);
    let outcome: LibraryOutcome | null = null;
    void service.openFromLibrary(T1).then((o) => (outcome = o));
    await run(2000);
    expect(hook.waiting()).toHaveLength(1);
    service.dropTab(T1);
    await flush();
    expect(hook.waiting()).toEqual([]);
    expect(outcome).not.toBeNull();
    // Nothing wants status now: none goes out, and no timer of the poller's runs.
    const before = statusCount();
    await run(STATUS_EVERY_MS * 6);
    expect(statusCount()).toBe(before);
    expect(service.poller.asking).toBe(false);
    // The game never saw the request; another tab's action runs.
    expect(hook.seen.filter((s) => s.op === 'library-export')).toEqual([]);
    expect(await drive(service.mediaSave(T2))).toEqual({ kind: 'done', text: TEXT.library.media.saved, lines: [] });
    expect(opened).toEqual([]);
  });

  it('a closed tab\'s taken request runs on in the game, and its late result is removed when it comes', async () => {
    hook.script.finalize = () => 'take';
    let outcome: LibraryOutcome | null = null;
    void service.save(T1, { mode: 'anywhere', gamePicture: false }).then((o) => (outcome = o));
    await run(1000);
    expect(finalizes()).toHaveLength(1);
    service.dropTab(T1);
    await flush();
    expect(outcome).not.toBeNull();
    // The slot is free at once.
    hook.script.status = () => ready({ inDesigner: true });
    hook.script['media-save'] = () => ({ sent: true, serverOutcome: 'saved' });
    expect((await drive(service.mediaSave(T2))).kind).toBe('done');
    hook.answer(finalizes()[0]!.id, { passed: true, saveCalled: true });
    await run(500);
    expect(hook.results()).toEqual([]);
  });

  it('a tab closed before its request is written never sends it, and frees the slot at once', async () => {
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    hook.script.status = () => ready({ inDesigner: true });
    hook.script['media-save'] = () => ({ sent: true, serverOutcome: 'saved' });
    const held = heldThumbnail();
    const s2 = make(held.o);
    let outcome: LibraryOutcome | null = null;
    void s2.save(T1, { mode: 'anywhere', gamePicture: false }).then((o) => (outcome = o));
    for (let i = 0; i < 20 && !held.started(); i++) await run(250);
    expect(held.started()).toBe(true);
    s2.dropTab(T1);
    // Another tab's action may start while the closed tab's render still runs.
    expect((await drive(s2.mediaSave(T2))).kind).toBe('done');
    held.release();
    await run(2000);
    expect(outcome).not.toBeNull();
    expect(finalizes()).toEqual([]);
    expect(hook.waiting()).toEqual([]);
    const thumbsLeft = join(root, 'userData', 'library');
    expect(existsSync(thumbsLeft) ? readdirSync(thumbsLeft) : []).toEqual([]);
    s2.quit();
  });

  it('quitting before a request is written: nothing is written after it, and no timer is left', async () => {
    hook.script.finalize = () => ({ passed: true, sizeOk: true, saveCalled: true });
    const held = heldThumbnail();
    const s2 = make(held.o);
    s2.want(T2, 'panel', true);
    let outcome: LibraryOutcome | null = null;
    void s2.save(T1, { mode: 'anywhere', gamePicture: false }).then((o) => (outcome = o));
    for (let i = 0; i < 20 && !held.started(); i++) await run(250);
    s2.quit();
    held.release();
    await run(2000);
    expect(outcome).not.toBeNull();
    expect(finalizes()).toEqual([]);
    expect(hook.waiting()).toEqual([]);
    expect(clock.running).toBe(0);
    // After quit no action starts.
    expect(await drive(s2.mediaSave(T1))).toEqual({ kind: 'stopped', text: TEXT.library.withdrawn, lines: [] });
    expect(hook.waiting()).toEqual([]);
  });

  it('a tab\'s page that crashes during a wait drops the action: the untaken request is withdrawn, the slot is free, and status asking stops', async () => {
    hook.script.status = () => ready({ inDesigner: true, waiting: 'the game has a dialog open or is in the middle of a step' });
    hook.script['library-export'] = () => 'leave';
    hook.script['media-save'] = () => ({ sent: true, serverOutcome: 'saved' });
    service.want(T1, 'box', true);
    let outcome: LibraryOutcome | null = null;
    void service.openFromLibrary(T1).then((o) => (outcome = o));
    await run(2000);
    expect(hook.waiting()).toHaveLength(1);
    service.pageGone(T1);
    await flush();
    expect(hook.waiting()).toEqual([]);
    expect(outcome).not.toBeNull();
    const before = statusCount();
    await run(STATUS_EVERY_MS * 6);
    expect(statusCount()).toBe(before);
    expect(hook.seen.filter((s) => s.op === 'library-export')).toEqual([]);
    expect(await drive(service.mediaSave(T2))).toEqual({ kind: 'done', text: TEXT.library.media.saved, lines: [] });
  });

  it('a tab\'s page that stops turns its panel and box off', async () => {
    service.want(T1, 'panel', true);
    service.want(T1, 'box', true);
    await run(1000);
    service.pageGone(T1);
    const before = statusCount();
    await run(STATUS_EVERY_MS * 3);
    expect(statusCount()).toBe(before);
  });
});
