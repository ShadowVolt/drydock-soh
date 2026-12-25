// SPDX-License-Identifier: MIT
import {
  chmodSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { EventEmitter } from 'node:events';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as nodeFs from 'node:fs';
import { readFile, rename } from 'node:fs/promises';
import {
  FileGuard,
  hashBytes,
  makeTexturesWatcher, makeWatcher,
  WATCH_REARM_DELAYS_MS,
  RENAME_RETRY_DELAYS_MS,
  watchFile,
  writeFileAtomic,
  writeFileAtomicSync,
  type Watcher,
} from '../src/main/file-guard';
import type { DiskEvent } from '../src/shared/ipc';

const bytes = (s: string): Uint8Array => new TextEncoder().encode(s);
const temps = (d: string): string[] => readdirSync(d).filter((n) => n.endsWith('.drydock-tmp'));

/** A watcher the test fires by hand: no file system events, no timers. */
class FakeWatcher {
  watched: string | null = null;
  private onEvent: (() => void) | null = null;
  readonly watch: Watcher = (path, onEvent) => {
    this.watched = path;
    this.onEvent = onEvent;
    return () => {
      if (this.onEvent === onEvent) {
        this.watched = null;
        this.onEvent = null;
      }
    };
  };
  /** What a change in the folder does: the guard's own callback runs, then the test awaits a recheck to settle it. */
  async fire(g: FileGuard): Promise<void> {
    this.onEvent?.();
    await g.recheck();
  }
}

describe('file guard', () => {
  let dir: string;
  let p: string;
  let fake: FakeWatcher;
  let g: FileGuard;
  let events: DiskEvent[];
  const mine = bytes('mine');
  const theirs = bytes('theirs');

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'drydock-guard-'));
    p = join(dir, 'Ship.SoH');
    writeFileSync(p, 'first');
    fake = new FakeWatcher();
    g = new FileGuard({ watch: fake.watch });
    events = [];
    g.onDisk((e) => events.push(e));
  });
  afterEach(() => {
    g.close();
    try {
      chmodSync(dir, 0o755);
    } catch {
      // the folder may be gone already
    }
    rmSync(dir, { recursive: true, force: true });
  });

  it('hashes bytes as SHA-256 hex', () => {
    expect(hashBytes(bytes('abc'))).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
  });

  it('forget lets go of the file and its watch but keeps the listeners', async () => {
    await g.open(p);
    expect(fake.watched).toBe(p);
    (g as unknown as { forget?: () => void }).forget?.();
    expect(g.path).toBeNull();
    expect(fake.watched).toBeNull();
    // Still listening: the next file's changes are reported.
    await g.open(p);
    writeFileSync(p, 'changed outside');
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'changed' }]);
  });

  it('its own save raises no warning', async () => {
    expect(Buffer.from(await g.open(p)).toString()).toBe('first');
    expect(fake.watched).toBe(p);
    expect(await g.write(p, mine, false)).toBe('written');
    expect(readFileSync(p)).toEqual(Buffer.from(mine));
    await fake.fire(g);
    await fake.fire(g);
    expect(events).toEqual([]);
    expect(temps(dir)).toEqual([]);
  });

  it('an outside change is reported once per new content', async () => {
    await g.open(p);
    writeFileSync(p, theirs);
    await fake.fire(g);
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'changed' }]);
    writeFileSync(p, 'theirs again');
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'changed' }, { kind: 'changed' }]);
  });

  it('a deleted file is reported, and saving writes it again', async () => {
    await g.open(p);
    unlinkSync(p);
    await fake.fire(g);
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'deleted' }]);
    expect(await g.write(p, mine, false)).toBe('written');
    expect(readFileSync(p)).toEqual(Buffer.from(mine));
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'deleted' }]);
  });

  it('saving over an outside change needs the say-so', async () => {
    await g.open(p);
    writeFileSync(p, theirs);
    expect(await g.write(p, mine, false)).toBe('changed-on-disk');
    expect(readFileSync(p)).toEqual(Buffer.from(theirs));
    expect(await g.write(p, mine, true)).toBe('written');
    expect(readFileSync(p)).toEqual(Buffer.from(mine));
    // Now ours again: the next save needs no say-so, and the same outside content later is news again.
    expect(await g.write(p, bytes('mine 2'), false)).toBe('written');
    writeFileSync(p, theirs);
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'changed' }]);
  });

  it('reread reads what is on disk, and adopting it makes it the new baseline', async () => {
    await g.open(p);
    writeFileSync(p, theirs);
    await fake.fire(g);
    const read = await g.reread();
    expect(Buffer.from(read)).toEqual(Buffer.from(theirs));
    // Read but not adopted (the page refused it): the baseline is still the old content.
    expect(await g.write(p, mine, false)).toBe('changed-on-disk');
    g.adopt(p, read);
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'changed' }]);
    expect(await g.write(p, mine, false)).toBe('written');
  });

  it('Save As moves the watch to the new file', async () => {
    await g.open(p);
    const q = join(dir, 'Copy.SoH');
    expect(await g.write(q, mine, false)).toBe('written');
    expect(g.path).toBe(q);
    expect(fake.watched).toBe(q);
    writeFileSync(q, theirs);
    await fake.fire(g);
    expect(events).toEqual([{ kind: 'changed' }]);
  });

  it('a failed write leaves the file and no temporary file', async () => {
    // Forced the same way on both systems: the target path is a folder, so the rename fails after the temp file is
    // written.
    const dirAsTarget = join(dir, 'Folder.SoH');
    mkdirSync(dirAsTarget);
    await expect(writeFileAtomic(dirAsTarget, mine)).rejects.toThrow();
    expect(temps(dir)).toEqual([]);
    expect(readdirSync(dirAsTarget)).toEqual([]);
  });

  it('a failed Save As keeps the design on its old file, watched and unchanged', async () => {
    await g.open(p);
    const dirAsTarget = join(dir, 'Folder.SoH');
    mkdirSync(dirAsTarget);
    await expect(g.write(dirAsTarget, mine, true)).rejects.toThrow();
    expect(g.path).toBe(p);
    expect(fake.watched).toBe(p);
    expect(temps(dir)).toEqual([]);
    expect(readFileSync(p, 'utf8')).toBe('first');
    // The remembered content is still the old file's: no false warning, and a plain save still goes through.
    await fake.fire(g);
    expect(events).toEqual([]);
    expect(await g.write(p, mine, false)).toBe('written');
  });

  // Skipped on Windows, where a folder's read-only flag doesn't stop files being made in it. Skipped as root too,
  // since root writes through 0o555.
  it.skipIf(process.platform === 'win32' || process.getuid?.() === 0)(
    'a read-only folder: the error names the reason and the file is as it was',
    async () => {
      await g.open(p);
      chmodSync(dir, 0o555);
      await expect(g.write(p, mine, true)).rejects.toMatchObject({
        code: 'EACCES',
      });
      expect(readFileSync(p, 'utf8')).toBe('first');
      expect(temps(dir)).toEqual([]);
      // The failed save left the remembered content alone: the unchanged file raises nothing.
      await fake.fire(g);
      expect(events).toEqual([]);
    },
  );

  describe("a save writes the user's file, as it is set up", () => {
    it('a design reached through a link: the link stays, its target gets the bytes', async (ctx) => {
      const realDir = join(dir, 'real');
      mkdirSync(realDir);
      const target = join(realDir, 'Ship.SoH');
      writeFileSync(target, 'first');
      const link = join(dir, 'Link.SoH');
      try {
        symlinkSync(target, link, 'file');
      } catch {
        console.warn('this system refused to make a file link (Windows without Developer Mode), so the link case was not checked');
        ctx.skip();
        return;
      }
      await writeFileAtomic(link, mine);
      expect(lstatSync(link).isSymbolicLink()).toBe(true);
      expect(readFileSync(target)).toEqual(Buffer.from(mine));
      expect(temps(dir)).toEqual([]);
      expect(temps(realDir)).toEqual([]);
    });

    it('a link is followed: the save goes beside, and over, the real file (injected lookup, every system)', async () => {
      const realDir = join(dir, 'real');
      mkdirSync(realDir);
      const target = join(realDir, 'Ship.SoH');
      writeFileSync(target, 'first');
      const link = join(dir, 'Link.SoH'); // stands for a link: the injected realpath leads it to `target`
      writeFileSync(link, 'first');
      const renamed: [string, string][] = [];
      await writeFileAtomic(link, mine, {
        fs: {
          lstat: async (q) => ({ isSymbolicLink: () => q === link }),
          realpath: async (q) => (q === link ? target : q),
        },
        rename: async (from, to) => {
          renamed.push([from, to]);
          await rename(from, to);
        },
      });
      expect(readFileSync(target)).toEqual(Buffer.from(mine));
      expect(readFileSync(link, 'utf8')).toBe('first');
      expect(renamed).toEqual([[join(realDir, '.Ship.SoH.drydock-tmp'), target]]);
    });

    it("the temporary file takes the file's mode before it replaces it (injected, as on Linux)", async () => {
      const chmods: [string, number][] = [];
      await writeFileAtomic(p, mine, {
        platform: 'linux',
        fs: {
          stat: async () => ({ mode: 0o100600 }),
          chmod: async (q, m) => void chmods.push([q, m]),
        },
      });
      expect(chmods).toEqual([[join(dir, '.Ship.SoH.drydock-tmp'), 0o600]]);
      expect(readFileSync(p)).toEqual(Buffer.from(mine));
    });

    it('a read-only file is refused before anything is written, on every system', async () => {
      chmodSync(p, 0o444);
      let renames = 0;
      try {
        await expect(
          writeFileAtomic(p, mine, {
            wait: async () => undefined,
            rename: async (from, to) => {
              renames += 1;
              await rename(from, to);
            },
          }),
        ).rejects.toMatchObject({ failure: 'read-only' });
        expect(renames).toBe(0);
        expect(readFileSync(p, 'utf8')).toBe('first');
        expect(temps(dir)).toEqual([]);
      } finally {
        chmodSync(p, 0o644);
      }
    });

    // Windows keeps no Unix mode bits: only the read-only flag, covered above.
    it.skipIf(process.platform === 'win32')("the file's mode is kept", async () => {
      chmodSync(p, 0o600);
      await writeFileAtomic(p, mine);
      expect(statSync(p).mode & 0o777).toBe(0o600);
      chmodSync(p, 0o640);
      await writeFileAtomic(p, theirs);
      expect(statSync(p).mode & 0o777).toBe(0o640);
      expect(readFileSync(p)).toEqual(Buffer.from(theirs));
    });
  });

  it('a check still reading when a save starts does not report the save', async () => {
    // The check's read is held open until the save has finished, so the check reads the old file while the guard
    // already remembers the new content. It has to notice the save and check again, not call it an outside change.
    let hold = false;
    let reading: () => void = () => undefined;
    let release: () => void = () => undefined;
    const readStarted = new Promise<void>((r) => (reading = r));
    const gate = new Promise<void>((r) => (release = r));
    const read = async (path: string): Promise<Uint8Array> => {
      const b = await readFile(path);
      if (hold) {
        hold = false;
        reading();
        await gate;
      }
      return b;
    };
    const held = new FileGuard({ watch: fake.watch, read });
    const seen: DiskEvent[] = [];
    held.onDisk((e) => seen.push(e));
    await held.open(p);
    hold = true;
    const check = held.recheck();
    await readStarted;
    expect(await held.write(p, mine, true)).toBe('written');
    release();
    await check;
    expect(seen).toEqual([]);
    // Nothing was remembered as reported: an outside change to other content is still news.
    writeFileSync(p, theirs);
    await fake.fire(held);
    expect(seen).toEqual([{ kind: 'changed' }]);
    held.close();
  });

  describe('a rename refused on Windows (another program has the file open)', () => {
    const locked = (): NodeJS.ErrnoException =>
      Object.assign(new Error('EPERM: operation not permitted, rename'), {
        code: 'EPERM',
      });
    const noWait = async (): Promise<void> => undefined;

    it('is tried again, and the save goes through once the file is let go', async () => {
      let tries = 0;
      const flaky = async (from: string, to: string): Promise<void> => {
        tries += 1;
        if (tries <= 2) throw locked();
        await rename(from, to);
      };
      await writeFileAtomic(p, mine, {
        rename: flaky,
        platform: 'win32',
        wait: noWait,
      });
      expect(tries).toBe(3);
      expect(readFileSync(p)).toEqual(Buffer.from(mine));
      expect(temps(dir)).toEqual([]);
    });

    it.each(['EPERM', 'EACCES', 'EBUSY'])(
      '%s held for good: one error, the file unchanged, no temporary file',
      async (code) => {
        let tries = 0;
        const waits: number[] = [];
        const err = Object.assign(new Error(`${code}: rename`), { code });
        const stuck = async (): Promise<void> => {
          tries += 1;
          throw err;
        };
        const g2 = new FileGuard({
          watch: fake.watch,
          atomic: {
            rename: stuck,
            platform: 'win32',
            wait: async (ms) => void waits.push(ms),
          },
        });
        await g2.open(p);
        await expect(g2.write(p, mine, true)).rejects.toBe(err);
        expect(tries).toBe(RENAME_RETRY_DELAYS_MS.length + 1);
        expect(waits).toEqual([...RENAME_RETRY_DELAYS_MS]);
        expect(readFileSync(p, 'utf8')).toBe('first');
        expect(temps(dir)).toEqual([]);
        expect(g2.path).toBe(p);
        g2.close();
      },
    );

    it('is not tried again for other errors, nor on other systems', async () => {
      let tries = 0;
      const missing = async (): Promise<void> => {
        tries += 1;
        throw Object.assign(new Error('ENOENT: rename'), { code: 'ENOENT' });
      };
      await expect(
        writeFileAtomic(p, mine, {
          rename: missing,
          platform: 'win32',
          wait: noWait,
        }),
      ).rejects.toThrow();
      expect(tries).toBe(1);
      tries = 0;
      const stuck = async (): Promise<void> => {
        tries += 1;
        throw locked();
      };
      await expect(
        writeFileAtomic(p, mine, {
          rename: stuck,
          platform: 'linux',
          wait: noWait,
        }),
      ).rejects.toThrow();
      expect(tries).toBe(1);
      expect(readFileSync(p, 'utf8')).toBe('first');
      expect(temps(dir)).toEqual([]);
    });

    it('the synchronous save (settings) is tried again the same way', () => {
      let tries = 0;
      const waits: number[] = [];
      const fs = {
        ...nodeFs,
        renameSync: (from: nodeFs.PathLike, to: nodeFs.PathLike) => {
          tries += 1;
          if (tries <= 2) throw locked();
          nodeFs.renameSync(from, to);
        },
      } as typeof nodeFs;
      writeFileAtomicSync(p, mine, fs, {
        platform: 'win32',
        wait: (ms) => void waits.push(ms),
      });
      expect(tries).toBe(3);
      expect(waits).toEqual(RENAME_RETRY_DELAYS_MS.slice(0, 2));
      expect(readFileSync(p)).toEqual(Buffer.from(mine));
      tries = -100;
      waits.length = 0;
      expect(() =>
        writeFileAtomicSync(p, theirs, fs, {
          platform: 'win32',
          wait: (ms) => void waits.push(ms),
        }),
      ).toThrow(/EPERM/);
      expect(waits).toEqual([...RENAME_RETRY_DELAYS_MS]);
      expect(readFileSync(p)).toEqual(Buffer.from(mine));
      expect(temps(dir)).toEqual([]);
    });
  });

  it('the real watcher sees a replace-by-rename', async () => {
    const other = join(dir, 'other.tmp');
    writeFileSync(other, 'replacement');
    let stop: (() => void) | undefined;
    // The test's timeout is the only net: no polling, no clock.
    const seen = new Promise<void>((resolve) => {
      stop = watchFile(p, resolve);
    });
    renameSync(other, p);
    await seen;
    stop?.();
    expect(readFileSync(p, 'utf8')).toBe('replacement');
  });

  describe('a watch that fails', () => {
    afterEach(() => vi.useRealTimers());

    /** fs.watch stand-in: `fail` calls throw, as fs.watch does when the folder is missing; the rest return a watch the
     * test can break. */
    function fakeFsWatch(fail: number) {
      const made: (EventEmitter & { closed: boolean; close(): void })[] = [];
      let calls = 0;
      const fsWatch = (_dir: string, _listener: (event: string, name: string | Buffer | null) => void) => {
        calls += 1;
        if (calls <= fail) throw Object.assign(new Error('ENOENT: no such file or directory, watch'), { code: 'ENOENT' });
        const w = Object.assign(new EventEmitter(), {
          closed: false,
          close() {
            w.closed = true;
          },
        });
        made.push(w);
        return w;
      };
      return { fsWatch, made, calls: () => calls };
    }

    it('is set up again, and the time it was down counts as a change', async () => {
      vi.useFakeTimers();
      const fs = fakeFsWatch(0);
      let events = 0;
      const stop = makeWatcher({ fsWatch: fs.fsWatch })(p, () => (events += 1));
      expect(fs.calls()).toBe(1);
      fs.made[0]!.emit('error', new Error('EPERM'));
      expect(fs.made[0]!.closed).toBe(true);
      await vi.advanceTimersByTimeAsync(WATCH_REARM_DELAYS_MS[0]! + 200);
      expect(fs.calls()).toBe(2);
      expect(fs.made[1]!.closed).toBe(false);
      expect(events).toBeGreaterThanOrEqual(1);
      stop();
      expect(fs.made[1]!.closed).toBe(true);
    });

    it('keeps trying while the folder is missing, and stops when told', async () => {
      vi.useFakeTimers();
      const fs = fakeFsWatch(3);
      let events = 0;
      const stop = makeWatcher({ fsWatch: fs.fsWatch })(p, () => (events += 1));
      expect(fs.calls()).toBe(1);
      const total = WATCH_REARM_DELAYS_MS.slice(0, 3).reduce((a, b) => a + b, 0);
      await vi.advanceTimersByTimeAsync(total + 200);
      expect(fs.calls()).toBe(4);
      expect(fs.made.length).toBe(1);
      expect(events).toBeGreaterThanOrEqual(1);
      fs.made[0]!.emit('error', new Error('gone'));
      stop();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(fs.calls()).toBe(4);
    });
  });

  describe('a watched folder that is deleted', () => {
    afterEach(() => vi.useRealTimers());
    /** What each system says of the folder itself: Windows its full path, over and over; inotify its own name, once. */
    for (const [platform, says] of [['win32', '\\\\?\\C:\\ships'], ['linux', 'ships']] as const) it(`is let go of, waited for and watched again, with nothing told meanwhile (${platform})`, async () => {
      vi.useFakeTimers();
      const made: { hear(event: string, name: string | null): void; closed: boolean }[] = [];
      let missing = false, calls = 0, events = 0;
      const fsWatch = (_dir: string, hear: (event: string, name: string | null) => void) => {
        calls++;
        if (missing) throw Object.assign(new Error('ENOENT'), { code: 'ENOENT' });
        const w = { hear, closed: false };
        made.push(w);
        return { on: () => undefined, close: () => void (w.closed = true) };
      };
      const stop = makeWatcher({ fsWatch: fsWatch as never, platform })(join('C:', 'ships', 'Ship.SoH'), () => (events += 1));
      made[0]!.hear('rename', 'Ship.SoH');
      await vi.advanceTimersByTimeAsync(200);
      expect(events).toBe(1);
      missing = true;
      for (let i = 0; i < 100 && !made[0]!.closed; i++) made[0]!.hear('rename', says);
      expect(made[0]!.closed).toBe(true);
      await vi.advanceTimersByTimeAsync(20_000);
      expect([events, made.length, calls < 10]).toEqual([1, 1, true]);
      missing = false;
      await vi.advanceTimersByTimeAsync(6000);
      expect([events, made.length, made[1]!.closed]).toEqual([2, 2, false]);
      stop();
      expect(made[1]!.closed).toBe(true);
    });

    it('costs nothing while it is gone, under the real watch', async () => {
      const d = join(dir, 'gone');
      mkdirSync(d);
      writeFileSync(join(d, 'a.SoH'), 'x');
      const stop = makeWatcher()(join(d, 'a.SoH'), () => undefined);
      await new Promise((r) => setTimeout(r, 200));
      rmSync(d, { recursive: true });
      await new Promise((r) => setTimeout(r, 300));
      const at = process.cpuUsage();
      await new Promise((r) => setTimeout(r, 1000));
      const { user, system } = process.cpuUsage(at);
      stop();
      expect((user + system) / 1000).toBeLessThan(500); // a spinning watch takes the whole second
    });
  });

  describe("the watch over a design's textures folder", () => {
    afterEach(() => vi.useRealTimers());
    type Listener = (event: string, name: string | null) => void;
    /** fs.watch stand-in whose events the test gives; `missing` makes it throw, as for a folder that isn't there. */
    const fake = () => {
      const made: { dir: string; recursive: boolean; hear: Listener; closed: boolean }[] = [];
      const o = { missing: false };
      const fsWatch = (folder: string, hear: Listener, recursive?: boolean) => {
        if (o.missing) throw Object.assign(new Error('ENOENT'), { code: 'ENOENT' });
        const w = { dir: folder, recursive: recursive === true, hear, closed: false };
        made.push(w);
        return { on: () => undefined, close: () => void (w.closed = true) };
      };
      return { o, made, fsWatch: fsWatch as never };
    };
    const folder = join('C:', 'ships', 'textures');
    const isPng = (n: string): boolean => n.toLowerCase().endsWith('.png');

    it('on Windows is on the folder above with its subfolders, and keeps the names in the textures folder', async () => {
      vi.useFakeTimers();
      const f = fake(), heard: (string[] | null)[] = [];
      const stop = makeTexturesWatcher({ fsWatch: f.fsWatch, platform: 'win32' })(folder, isPng, (n) => heard.push(n && [...n]));
      expect(f.made.map((w) => [w.dir, w.recursive])).toEqual([[join('C:', 'ships'), true]]);
      const { hear } = f.made[0]!;
      for (const n of ['Ship.SoH', 'other\\a.png', 'textures\\deep\\a.png', 'textures\\notes.txt', 'textures2\\a.png']) hear('change', n);
      await vi.advanceTimersByTimeAsync(500);
      expect(heard).toEqual([]);
      hear('rename', 'Textures\\A.png');
      hear('change', 'textures\\b.png');
      await vi.advanceTimersByTimeAsync(500);
      expect(heard.splice(0)).toEqual([['a.png', 'b.png']]);
      // The folder itself, or an event with no name: any file may be another now.
      hear('rename', 'textures');
      await vi.advanceTimersByTimeAsync(500);
      hear('change', null);
      await vi.advanceTimersByTimeAsync(500);
      expect(heard).toEqual([null, null]);
      stop();
      expect(f.made[0]!.closed).toBe(true);
    });

    it('lets go for a while when the folder around it is busy, and then looks at every file', async () => {
      vi.useFakeTimers();
      const f = fake(), heard: unknown[] = [];
      const stop = makeTexturesWatcher({ fsWatch: f.fsWatch, platform: 'win32' })(folder, isPng, (n) => heard.push(n));
      for (let i = 0; i < 5000; i++) if (!f.made[0]!.closed) f.made[0]!.hear('change', `out\\f${i}`);
      expect(f.made[0]!.closed).toBe(true);
      expect(heard).toEqual([]);
      await vi.advanceTimersByTimeAsync(10_000);
      expect([f.made.length, f.made[1]!.closed, heard]).toEqual([2, false, [null]]);
      // A few events a second are no such thing.
      for (let i = 0; i < 200; i++) {
        f.made[1]!.hear('change', 'Ship.SoH');
        await vi.advanceTimersByTimeAsync(100);
      }
      expect(f.made).toHaveLength(2);
      for (let i = 0; i < 5000; i++) if (!f.made[1]!.closed) f.made[1]!.hear('change', `out\\f${i}`);
      stop();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(f.made).toHaveLength(2);
    });

    it('is set up again when the folder at its path is another one, and left alone while it is away or the same', async () => {
      for (const platform of ['win32', 'linux'] as const) {
        vi.useFakeTimers();
        const f = fake(), heard: unknown[] = [], asked = new Set<string>();
        let id: string | null = '1:1';
        const stop = makeTexturesWatcher({ fsWatch: f.fsWatch, platform, folderId: async (d) => (asked.add(d), id) })(folder, isPng, (n) => heard.push(n));
        await vi.advanceTimersByTimeAsync(60_000);
        id = null; // moved away: the watch follows it, and it may come back
        await vi.advanceTimersByTimeAsync(60_000);
        id = '1:1';
        await vi.advanceTimersByTimeAsync(60_000);
        expect([f.made.length, heard]).toEqual([1, []]);
        id = '1:2';
        await vi.advanceTimersByTimeAsync(5000);
        expect([f.made.length, f.made[0]!.closed, f.made[1]!.closed, heard]).toEqual([2, true, false, [null]]);
        await vi.advanceTimersByTimeAsync(60_000);
        expect(f.made).toHaveLength(2);
        expect([...asked]).toEqual([platform === 'win32' ? join('C:', 'ships') : folder]);
        stop();
        expect(vi.getTimerCount()).toBe(0);
        vi.useRealTimers();
      }
    });

    it('elsewhere is on the folder itself, and is set up again when that goes, however long it is away', async () => {
      vi.useFakeTimers();
      const f = fake(), heard: unknown[] = [];
      const stop = makeTexturesWatcher({ fsWatch: f.fsWatch, platform: 'linux' })(folder, isPng, (n) => heard.push(n && [...n]));
      expect(f.made.map((w) => [w.dir, w.recursive])).toEqual([[folder, false]]);
      f.made[0]!.hear('rename', 'a.png');
      await vi.advanceTimersByTimeAsync(500);
      expect(heard.splice(0)).toEqual([['a.png']]);
      f.o.missing = true;
      f.made[0]!.hear('rename', 'textures'); // what inotify says of the folder itself as it is deleted or moved away
      await vi.advanceTimersByTimeAsync(12_000);
      expect([f.made.length, f.made[0]!.closed]).toEqual([1, true]);
      f.o.missing = false;
      heard.length = 0;
      await vi.advanceTimersByTimeAsync(6000);
      expect([f.made.length, f.made[1]!.closed, heard]).toEqual([2, false, [null]]);
      stop();
    });
  });
});
