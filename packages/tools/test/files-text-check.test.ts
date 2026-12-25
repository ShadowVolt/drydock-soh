// SPDX-License-Identifier: MIT
// rootedFiles decides on the path's text before it touches the disk. A path outside the project folder is refused
// without any file-system call, so a network path (\\host\share\x.SoH) never makes Windows contact that host and offer
// the user's credentials, and a path's existence elsewhere can't be probed. Errors the system gives for a path that
// passed the text check come back as refusals that name the project folder, not raw system errors.
//
// The file-system functions files.ts uses are wrapped here so each call is recorded. A wrapped call on a path that starts
// with two slashes throws at once instead of reaching the system, so no test here can make a network request, even
// against code that would make one.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FileRefused, rootedFiles } from '../src/files';

const fsLog = vi.hoisted(() => ({
  calls: [] as string[],
  /** A path containing one of these words fails with that code, as if the system had said so. */
  failWith: new Map<string, string>(),
}));

vi.mock('node:fs', async (importOriginal) => {
  const actual = await importOriginal<typeof import('node:fs')>();
  const seen = (name: string, p: unknown): void => {
    const s = String(p);
    fsLog.calls.push(`${name} ${s}`);
    if (/^[\\/]{2}/.test(s)) throw Object.assign(new Error(`test: ${name} of a network or device path`), { code: 'UNKNOWN' });
    for (const [word, code] of fsLog.failWith) {
      if (s.includes(word)) throw Object.assign(new Error(`${code}: test failure, ${name} '${s}'`), { code });
    }
  };
  const realpathSync = Object.assign(
    (p: string, ...rest: never[]) => (seen('realpath', p), actual.realpathSync(p, ...rest)),
    { native: (p: string, ...rest: never[]) => (seen('realpath', p), actual.realpathSync.native(p, ...rest)) },
  );
  return {
    ...actual,
    lstatSync: (p: string, ...rest: never[]) => (seen('lstat', p), actual.lstatSync(p, ...rest)),
    realpathSync,
  };
});

vi.mock('node:fs/promises', async (importOriginal) => {
  const actual = await importOriginal<typeof import('node:fs/promises')>();
  const seen = (name: string, p: unknown): void => {
    const s = String(p);
    fsLog.calls.push(`${name} ${s}`);
    if (/^[\\/]{2}/.test(s)) throw Object.assign(new Error(`test: ${name} of a network or device path`), { code: 'UNKNOWN' });
    for (const [word, code] of fsLog.failWith) {
      if (s.includes(word)) throw Object.assign(new Error(`${code}: test failure, ${name} '${s}'`), { code });
    }
  };
  return {
    ...actual,
    readFile: async (p: string, ...rest: never[]) => (seen('readFile', p), actual.readFile(p, ...rest)),
    writeFile: async (p: string, data: Uint8Array) => (seen('writeFile', p), actual.writeFile(p, data)),
    mkdir: async (p: string, ...rest: never[]) => (seen('mkdir', p), actual.mkdir(p, ...rest)),
  };
});

let base: string;
let root: string;
let outside: string;

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-files-text-'));
  root = join(base, 'project');
  outside = join(base, 'elsewhere');
  mkdirSync(root);
  mkdirSync(outside);
  writeFileSync(join(root, 'inside.SoH'), Uint8Array.of(1, 2, 3));
  writeFileSync(join(outside, 'secret.SoH'), Uint8Array.of(9, 9, 9));
  fsLog.failWith.clear();
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

/** A rootedFiles for the test's root, with the calls its setup made cleared. */
const fresh = (): ReturnType<typeof rootedFiles> => {
  const f = rootedFiles(root);
  fsLog.calls.length = 0;
  return f;
};

/** The error `p` rejects with; fails when it resolves. */
async function rejection(p: Promise<unknown>): Promise<Error> {
  try {
    await p;
  } catch (e) {
    return e as Error;
  }
  throw new Error('expected a refusal, got none');
}

/** Passes when reading and writing `p` through `f` are both refused as outside the root, with no file-system call. */
async function refusedUntouched(p: string, f = fresh()): Promise<void> {
  fsLog.calls.length = 0;
  for (const e of [await rejection(f.read(p)), await rejection(f.write(p, Uint8Array.of(1)))]) {
    expect(e).toBeInstanceOf(FileRefused);
    expect(e.message).toContain('is outside the project folder');
    expect(e.message).toContain(root);
  }
  expect(fsLog.calls).toEqual([]);
}

const onWindows = process.platform === 'win32';

describe('rootedFiles: the text check comes before the disk', () => {
  it('refuses an absolute path elsewhere with no file-system call', async () => {
    await refusedUntouched(join(outside, 'secret.SoH'));
    await refusedUntouched(join(outside, 'missing-folder', 'x.SoH'));
  });

  it('refuses a path that climbs out with .. with no file-system call', async () => {
    await refusedUntouched(join('..', 'elsewhere', 'secret.SoH'));
  });

  // Windows path forms. On other systems a backslash is an ordinary character in a file name, so these strings are
  // names inside the root there, and the tests apply only on Windows.
  describe.runIf(onWindows)('Windows network and device paths', () => {
    it('refuses a network path with no file-system call, naming the root', async () => {
      await refusedUntouched('\\\\unreachable.invalid\\share\\x.SoH');
    });

    it('refuses a network path written with forward slashes, with no file-system call', async () => {
      await refusedUntouched('//unreachable.invalid/share/x.SoH');
      await refusedUntouched('/\\unreachable.invalid\\share\\x.SoH');
    });

    it('refuses \\\\?\\UNC\\, \\\\?\\ and \\\\.\\ paths with no file-system call', async () => {
      await refusedUntouched('\\\\?\\UNC\\unreachable.invalid\\share\\x.SoH');
      await refusedUntouched('\\\\.\\pipe\\x');
      await refusedUntouched('\\\\.\\GLOBALROOT\\Device\\x');
      await refusedUntouched('\\\\?\\C:\\Windows\\win.ini');
      // The same file as an allowed one, written in the \\?\ form, is still refused: that form skips the system's own
      // path clean-up, so it is only taken when allowed exactly.
      await refusedUntouched(`\\\\?\\${join(root, 'inside.SoH')}`);
      await refusedUntouched(`\\\\.\\${join(root, 'inside.SoH')}`);
    });

    it('refuses a Windows device name inside the root with no file-system call, naming the root', async () => {
      for (const name of ['CON', 'nul.SoH', join('designs', 'COM1.SoH'), 'aux .SoH', 'Lpt9', 'conin$', 'PRN.txt:stream']) {
        const f = fresh();
        for (const e of [await rejection(f.read(name)), await rejection(f.write(name, Uint8Array.of(1)))]) {
          expect(e).toBeInstanceOf(FileRefused);
          expect(e.message).toContain('device');
          expect(e.message).toContain(root);
        }
        expect(fsLog.calls).toEqual([]);
      }
    });

    it('takes a network path given to allow() exactly, and only that one', async () => {
      const f = rootedFiles(root);
      f.allow('\\\\unreachable.invalid\\share\\x.SoH');
      fsLog.calls.length = 0;
      // Its sibling is refused on the text alone.
      await refusedUntouched('\\\\unreachable.invalid\\share\\y.SoH', f);
      // The allowed path itself passes the text check and is looked up; the test's stand-in for the system fails that
      // lookup, and the failure comes back as a refusal naming the root.
      fsLog.calls.length = 0;
      const e = await rejection(f.read('\\\\unreachable.invalid\\share\\x.SoH'));
      expect(fsLog.calls[0]).toBe('lstat \\\\unreachable.invalid\\share\\x.SoH');
      expect(e).toBeInstanceOf(FileRefused);
      expect(e.message).toContain(root);
    });
  });

  it('turns a system error on a path inside the root into a refusal naming the root', async () => {
    fsLog.failWith.set('locked', 'EACCES');
    mkdirSync(join(root, 'locked'));
    const f = fresh();
    for (const e of [
      await rejection(f.read(join('locked', 'x.SoH'))),
      await rejection(f.write(join('locked', 'x.SoH'), Uint8Array.of(1))),
    ]) {
      expect(e).toBeInstanceOf(FileRefused);
      expect(e.message).toContain(root);
      expect(e.message).toContain(join('locked', 'x.SoH'));
      expect(e.message).not.toMatch(/^EACCES/);
    }
  });

  it('says plainly that a file inside the root is not there, naming it from the root', async () => {
    const f = fresh();
    const e = await rejection(f.read(join('designs', 'nope.SoH')));
    expect(e).toBeInstanceOf(FileRefused);
    expect(e.message).toBe(`there is no file ${join('designs', 'nope.SoH')} in the project folder ${root}`);
  });

  it('still reads and writes inside the root through the wrapped calls', async () => {
    const f = fresh();
    expect([...(await f.read('inside.SoH'))]).toEqual([1, 2, 3]);
    await f.write(join('designs', 'new.SoH'), Uint8Array.of(4));
    expect([...(await f.read(join('designs', 'new.SoH')))]).toEqual([4]);
  });
});
