// SPDX-License-Identifier: MIT
// rootedFiles: the tools read and write inside the project folder the host starts them with, plus the paths named to
// allow(). Review Focus 1: a path outside the root (`..`, absolute elsewhere, a link out) is refused, naming the root.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { rootedFiles } from '../src/files';

/** When set, a write of a temporary file writes half its bytes and then fails, as a full disk does. */
const failWrites = vi.hoisted(() => ({ on: false }));
vi.mock('node:fs/promises', async (importOriginal) => {
  const real = await importOriginal<typeof import('node:fs/promises')>();
  return {
    ...real,
    writeFile: async (...args: Parameters<typeof real.writeFile>) => {
      const [path, data] = args;
      if (failWrites.on && typeof path === 'string' && path.endsWith('.part') && data instanceof Uint8Array) {
        await real.writeFile(path, data.subarray(0, data.length >> 1));
        throw Object.assign(new Error('ENOSPC: no space left on device'), { code: 'ENOSPC' });
      }
      return real.writeFile(...args);
    },
  };
});

let base: string;
let root: string;
let outside: string;

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-files-'));
  root = join(base, 'project');
  outside = join(base, 'elsewhere');
  mkdirSync(root);
  mkdirSync(outside);
  writeFileSync(join(root, 'inside.SoH'), Uint8Array.of(1, 2, 3));
  writeFileSync(join(outside, 'secret.SoH'), Uint8Array.of(9, 9, 9));
  writeFileSync(join(outside, 'other.SoH'), Uint8Array.of(8, 8, 8));
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

/** The message `p` rejects with; fails when it resolves. */
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** Passes when `msg` is the refusal of a path outside the root, which names the root. */
const expectOutside = (msg: string): void => {
  expect(msg).toContain('is outside the project folder');
  expect(msg).toContain(root);
};

/**
 * A link at `link` to the folder `target`: a junction on Windows (a symbolic link to a folder there needs a privilege
 * or developer mode; a junction doesn't, and the check treats both alike, since it resolves the real path), a symbolic
 * link elsewhere (where the type argument is ignored).
 */
const linkFolder = (target: string, link: string): void => symlinkSync(target, link, 'junction');

describe('rootedFiles', () => {
  it('reads and writes inside the root, by a path relative to it or an absolute one', async () => {
    const f = rootedFiles(root);
    expect([...(await f.read('inside.SoH'))]).toEqual([1, 2, 3]);
    expect([...(await f.read(join(root, 'inside.SoH')))]).toEqual([1, 2, 3]);
    await f.write(join('designs', 'new.SoH'), Uint8Array.of(4, 5));
    expect([...readFileSync(join(root, 'designs', 'new.SoH'))]).toEqual([4, 5]);
  });

  it('check refuses a path as read and write would, and reads and writes nothing', () => {
    const f = rootedFiles(root);
    f.check(join('sheets', 'new.png'));
    f.check('inside.SoH');
    expect(existsSync(join(root, 'sheets'))).toBe(false);
    let msg = '';
    try {
      f.check(join('..', 'elsewhere', 'new.png'));
    } catch (e) {
      msg = (e as Error).message;
    }
    expectOutside(msg);
    expect(existsSync(join(outside, 'new.png'))).toBe(false);
    f.allow(join(outside, 'new.png'));
    f.check(join(outside, 'new.png'));
  });

  it('takes a name that only starts with two dots as inside', async () => {
    const f = rootedFiles(root);
    await f.write('..notes.SoH', Uint8Array.of(7));
    expect([...(await f.read('..notes.SoH'))]).toEqual([7]);
  });

  it('refuses a path that climbs out with .., naming the root', async () => {
    const f = rootedFiles(root);
    const up = join('..', 'elsewhere', 'secret.SoH');
    expectOutside(await refusal(f.read(up)));
    expectOutside(await refusal(f.write(join('..', 'elsewhere', 'new.SoH'), Uint8Array.of(1))));
    expect(existsSync(join(outside, 'new.SoH'))).toBe(false);
  });

  it('refuses an absolute path elsewhere, naming the root', async () => {
    const f = rootedFiles(root);
    expectOutside(await refusal(f.read(join(outside, 'secret.SoH'))));
    expectOutside(await refusal(f.write(join(outside, 'secret.SoH'), Uint8Array.of(1))));
    expect([...readFileSync(join(outside, 'secret.SoH'))]).toEqual([9, 9, 9]);
  });

  it('refuses a path through a link that leads out of the root, naming the root', async () => {
    linkFolder(outside, join(root, 'out'));
    const f = rootedFiles(root);
    expectOutside(await refusal(f.read(join('out', 'secret.SoH'))));
    expectOutside(await refusal(f.write(join('out', 'new.SoH'), Uint8Array.of(1))));
    expect(existsSync(join(outside, 'new.SoH'))).toBe(false);
  });

  it('refuses writing through a link whose target is missing', async () => {
    linkFolder(join(outside, 'not-yet'), join(root, 'dangling'));
    const f = rootedFiles(root);
    const msg = await refusal(f.write(join('dangling', 'new.SoH'), Uint8Array.of(1)));
    expect(msg).toContain(root);
    expect(msg).toContain("goes through a link to a place that doesn't exist");
    expect(existsSync(join(outside, 'not-yet'))).toBe(false);
  });

  it('allows a link that stays inside the root', async () => {
    mkdirSync(join(root, 'real'));
    writeFileSync(join(root, 'real', 'a.SoH'), Uint8Array.of(6));
    linkFolder(join(root, 'real'), join(root, 'alias'));
    expect([...(await rootedFiles(root).read(join('alias', 'a.SoH')))]).toEqual([6]);
  });

  it('after allow(p), reads and writes exactly p and nothing beside it', async () => {
    const f = rootedFiles(root);
    const p = join(outside, 'secret.SoH');
    f.allow(p);
    expect([...(await f.read(p))]).toEqual([9, 9, 9]);
    await f.write(p, Uint8Array.of(5));
    expect([...readFileSync(p)]).toEqual([5]);
    expectOutside(await refusal(f.read(join(outside, 'other.SoH'))));
    expectOutside(await refusal(f.write(join(outside, 'new.SoH'), Uint8Array.of(1))));
  });

  it('allow() takes a file that does not exist yet, for a save', async () => {
    const f = rootedFiles(root);
    const p = join(outside, 'later.SoH');
    f.allow(p);
    await f.write(p, Uint8Array.of(3));
    expect([...readFileSync(p)]).toEqual([3]);
  });

  it('an allowed path reached through a link out still counts as that path', async () => {
    linkFolder(outside, join(root, 'out'));
    const f = rootedFiles(root);
    f.allow(join(outside, 'secret.SoH'));
    expect([...(await f.read(join('out', 'secret.SoH')))]).toEqual([9, 9, 9]);
    expectOutside(await refusal(f.read(join('out', 'other.SoH'))));
  });

  it('sameFile goes by where two paths lead: spelling, links and (on Windows) case', () => {
    const f = rootedFiles(root);
    expect(f.sameFile('inside.SoH', join('.', 'sub', '..', 'inside.SoH'))).toBe(true);
    expect(f.sameFile('inside.SoH', join(root, 'inside.SoH'))).toBe(true);
    expect(f.sameFile('inside.SoH', 'other.SoH')).toBe(false);
    // A file that isn't there yet still compares by its resolved path.
    expect(f.sameFile('new.SoH', join(root, 'new.SoH'))).toBe(true);
    expect(f.sameFile('INSIDE.soh', 'inside.SoH')).toBe(process.platform === 'win32');
    mkdirSync(join(root, 'real'));
    writeFileSync(join(root, 'real', 'a.SoH'), Uint8Array.of(6));
    linkFolder(join(root, 'real'), join(root, 'alias'));
    expect(f.sameFile(join('alias', 'a.SoH'), join('real', 'a.SoH'))).toBe(true);
    // A path outside the root is compared by its text alone, with no look-up.
    expect(f.sameFile(join(outside, 'secret.SoH'), join(outside, 'secret.SoH'))).toBe(true);
    expect(f.sameFile(join(outside, 'secret.SoH'), 'inside.SoH')).toBe(false);
  });
});

describe('rootedFiles.writeNew: a new file, whole, never over another', () => {
  afterEach(() => {
    failWrites.on = false;
  });

  it('writes a new file whole and leaves nothing else; false, changing nothing, when a file is there', async () => {
    const f = rootedFiles(root);
    expect(await f.writeNew(join('pics', 'side.png'), Uint8Array.of(1, 2))).toBe(true);
    expect([...readFileSync(join(root, 'pics', 'side.png'))]).toEqual([1, 2]);
    expect(await f.writeNew(join('pics', 'side.png'), Uint8Array.of(3))).toBe(false);
    expect([...readFileSync(join(root, 'pics', 'side.png'))]).toEqual([1, 2]);
    expect(readdirSync(join(root, 'pics'))).toEqual(['side.png']);
  });

  it('a write that fails part way leaves no file at all', async () => {
    const f = rootedFiles(root);
    mkdirSync(join(root, 'pics'));
    failWrites.on = true;
    await expect(f.writeNew(join('pics', 'side.png'), Uint8Array.of(1, 2, 3, 4))).rejects.toThrow(/ENOSPC/);
    expect(readdirSync(join(root, 'pics'))).toEqual([]);
  });

  it('is refused where write is refused', async () => {
    const f = rootedFiles(root);
    await expect(f.writeNew(join('..', 'out.png'), Uint8Array.of(1))).rejects.toThrow();
  });
});

describe('rootedFiles: the companion of an allowed design', () => {
  /** A link at `link` to `target` (a folder or a file); null when the system won't make one (no privilege for file links). */
  const tryLink = (target: string, link: string): boolean => {
    try {
      symlinkSync(target, link, 'file');
      return true;
    } catch {
      return false;
    }
  };

  it('allowing X.SOH (any case) allows X.drydock.json, and allowing ref.png allows no companion', async () => {
    writeFileSync(join(outside, 'X.drydock.json'), '{}');
    writeFileSync(join(outside, 'ref.png'), Uint8Array.of(1));
    writeFileSync(join(outside, 'ref.png.drydock.json'), '{}');
    const f = rootedFiles(root);
    f.allow(join(outside, 'X.SOH'));
    f.allow(join(outside, 'ref.png'));
    await f.read(join(outside, 'X.drydock.json'));
    await f.read(join(outside, 'ref.png'));
    expectOutside(await refusal(f.read(join(outside, 'ref.png.drydock.json'))));
  });

  it('a companion that is a link is refused like a linked design, and nothing is read or written through it', async () => {
    const far = mkdtempSync(join(base, 'far-'));
    writeFileSync(join(far, 'target.json'), 'untouched');
    const link = join(outside, 'Far.drydock.json');
    if (!tryLink(join(far, 'target.json'), link)) {
      console.warn('skipped the file-link half: this system will not make a link to a file here');
      return;
    }
    const f = rootedFiles(root);
    f.allow(join(outside, 'Far.SoH'));
    expect(await refusal(f.read(link))).toMatch(/leads to/);
    expect(await refusal(f.write(link, Uint8Array.of(7)))).toMatch(/leads to/);
    expect(() => f.check(link)).toThrow(/leads to/);
    expect(readFileSync(join(far, 'target.json'), 'utf8')).toBe('untouched');
  });

  it('a companion that is a link to a folder is refused the same way', async () => {
    const far = mkdtempSync(join(base, 'far-'));
    linkFolder(far, join(outside, 'Far.drydock.json'));
    const f = rootedFiles(root);
    f.allow(join(outside, 'Far.SoH'));
    expect(await refusal(f.read(join(outside, 'Far.drydock.json')))).toMatch(/leads to/);
    expect(await refusal(f.write(join(outside, 'Far.drydock.json'), Uint8Array.of(7)))).toMatch(/leads to/);
  });
});

describe('rootedFiles with no root (a window with no project folder)', () => {
  const HINT = 'Open a project folder first.';
  it('passes exactly the allowed files, refuses a relative path, and no refusal names a folder', async () => {
    const files = rootedFiles(null, { outsideHint: HINT });
    const secret = join(outside, 'secret.SoH');
    // Nothing passes before allow, and the refusal names no folder.
    const before = await refusal(files.read(secret));
    expect(before).toContain(HINT);
    // The path Claude gave is quoted back; no other folder is named.
    expect(before.replace(secret, '')).not.toContain(base);
    files.allow(secret);
    expect([...(await files.read(secret))]).toEqual([9, 9, 9]);
    await files.write(secret, Uint8Array.of(7));
    expect([...readFileSync(secret)]).toEqual([7]);
    // The design's companion comes with it, and nothing else beside it.
    expect(() => files.check(join(outside, 'secret.drydock.json'))).not.toThrow();
    const other = await refusal(files.read(join(outside, 'other.SoH')));
    expect(other).toContain(HINT);
    expect(other.replace(join(outside, 'other.SoH'), '')).not.toContain(base);
    // A relative path has nowhere to be taken from.
    const rel = await refusal(files.read('secret.SoH'));
    expect(rel).toMatch(/relative/);
    expect(rel).toContain(HINT);
    expect(() => files.check('../elsewhere/secret.SoH')).toThrow(/relative/);
    // A file copied next to an allowed one is not allowed.
    writeFileSync(join(outside, 'copy.SoH'), Uint8Array.of(1));
    expect(() => files.check(join(outside, 'copy.SoH'))).toThrow(HINT);
  });
});

describe('rootedFiles with no root: an allowed path that now leads elsewhere', () => {
  it('is refused without naming where it leads', () => {
    const files = rootedFiles(null, { outsideHint: 'HINT' });
    const sub = join(outside, 'sub');
    const other = join(base, 'other-place');
    mkdirSync(sub);
    mkdirSync(other);
    writeFileSync(join(sub, 'a.SoH'), 'a');
    writeFileSync(join(other, 'a.SoH'), 'b');
    files.allow(join(sub, 'a.SoH'));
    expect(() => files.check(join(sub, 'a.SoH'))).not.toThrow();
    rmSync(sub, { recursive: true });
    linkFolder(other, sub);
    let said = '';
    try {
      files.check(join(sub, 'a.SoH'));
    } catch (e) {
      said = (e as Error).message;
    }
    expect(said).toContain('HINT');
    expect(said).not.toContain('leads to');
    expect(said).not.toContain(other);
  });
});

describe('a design\'s references folder', () => {
  let dir: string;
  let dir2: string;
  const aBytes = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 1, 2, 3);
  beforeEach(() => {
    dir = join(base, 'away');
    mkdirSync(join(dir, 'references', 'sub'), { recursive: true });
    writeFileSync(join(dir, 'D.SoH'), Uint8Array.of(1));
    writeFileSync(join(dir, 'references', 'a.png'), aBytes);
    writeFileSync(join(dir, 'references', 'sub', 'b.png'), aBytes);
    writeFileSync(join(dir, 'x.txt'), 'x');
    if (process.platform !== 'win32') symlinkSync(join('..', 'x.txt'), join(dir, 'references', 'link.png'));
    dir2 = join(base, 'away2');
    mkdirSync(dir2);
    writeFileSync(join(dir2, 'D.SoH'), Uint8Array.of(1));
  });

  it('allow(design) lets Claude read its references folder, never write it, and refuses links and other files beside it', async () => {
    // dir: a temp folder outside the root, with D.SoH, references/a.png, references/sub/b.png, x.txt; on Linux and macOS also references/link.png → ../x.txt
    const f = rootedFiles(root); f.allow(join(dir, 'D.SoH'));
    await expect(f.read(join(dir, 'references', 'a.png'))).resolves.toBeInstanceOf(Uint8Array);
    await expect(f.write(join(dir, 'references', 'a.png'), new Uint8Array([1]))).rejects.toThrow(/read/);   // read-only outside the project folder
    await expect(f.write(join(dir, 'references', 'new.png'), new Uint8Array([1]))).rejects.toThrow();
    expect(readFileSync(join(dir, 'references', 'a.png'))).toEqual(Buffer.from(aBytes));
    for (const bad of ['x.txt', 'references/sub/b.png', 'references/../x.txt']) expect(() => f.check(join(dir, bad))).toThrow();
    await expect(f.read(join(dir, 'references', 'sub', 'b.png'))).rejects.toThrow();
    await expect(f.read(join(dir, 'x.txt'))).rejects.toThrow();
    if (process.platform !== 'win32') expect(() => f.check(join(dir, 'references', 'link.png'))).toThrow();
    if (process.platform !== 'win32') await expect(f.read(join(dir, 'references', 'link.png'))).rejects.toThrow();
    expect(() => f.check(join(dir, 'references', 'a.png'))).toThrow();   // check() is the write check: a picture Claude may read is still not one it may write
  });

  it('allow(design) lets Claude read its textures folder as it does references, never write it (Surface A)', async () => {
    mkdirSync(join(dir, 'textures', 'sub'), { recursive: true });
    writeFileSync(join(dir, 'textures', 't.png'), aBytes);
    writeFileSync(join(dir, 'textures', 'sub', 'u.png'), aBytes);
    const f = rootedFiles(root); f.allow(join(dir, 'D.SoH'));
    await expect(f.read(join(dir, 'textures', 't.png'))).resolves.toEqual(aBytes);
    await expect(f.write(join(dir, 'textures', 't.png'), new Uint8Array([1]))).rejects.toThrow(/textures folder.*can be read but not written/);
    await expect(f.read(join(dir, 'textures', 'sub', 'u.png'))).rejects.toThrow();
    await expect(f.read(join(dir, 'other', 't.png'))).rejects.toThrow();
  });

  it('inside the project folder its references folder follows the project rules, writes included', async () => {
    const f = rootedFiles(root); await f.write(join(root, 'references', 'x.png'), new Uint8Array([1])); expect(existsSync(join(root, 'references', 'x.png'))).toBe(true);
  });

  it.skipIf(process.platform === 'win32')('a references folder that is a link is refused', async () => {
    /* dir2/references → a folder elsewhere */
    symlinkSync(join(dir, 'references'), join(dir2, 'references'));
    const f = rootedFiles(root); f.allow(join(dir2, 'D.SoH')); expect(() => f.check(join(dir2, 'references', 'a.png'))).toThrow();
    await expect(f.read(join(dir2, 'references', 'a.png'))).rejects.toThrow();
  });
});

describe("a relative path, taken from the open design's folder", () => {
  let base: string, root: string, ship: string;
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-beside-'));
    [root, ship] = [join(base, 'project'), join(base, 'project', 'run 2')];
    for (const d of [join(ship, 'refs'), join(base, 'out', 'textures')]) mkdirSync(d, { recursive: true });
    writeFileSync(join(ship, 'refs', 'top.png'), 'beside');
    writeFileSync(join(base, 'out', 'secret.txt'), 'no');
    writeFileSync(join(base, 'out', 'textures', 'a.png'), 'texture');
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));
  const text = async (f: ReturnType<typeof rootedFiles>, p: string): Promise<string> => new TextDecoder().decode(await f.read(p));

  it('a relative write goes beside the design', async () => {
    const f = rootedFiles(root, { beside: () => ship });
    await f.write('renders/a.png', new Uint8Array([1]));
    expect(existsSync(join(ship, 'renders', 'a.png'))).toBe(true);
    expect(existsSync(join(root, 'renders'))).toBe(false);
    expect(f.full!('renders/a.png')).toBe(join(ship, 'renders', 'a.png'));
    expect(f.full!(join(root, 'x.png'))).toBe(join(root, 'x.png'));
  });

  it('the design folder is not doubled', async () => {
    const f = rootedFiles(root, { beside: () => ship });
    for (const written of ['run 2/b.png', `run 2${sep}b.png`, join('.', 'run 2', 'b.png')]) {
      expect(f.full!(written)).toBe(join(ship, 'b.png'));
    }
    expect(f.full!('run 2b.png')).toBe(join(ship, 'run 2b.png'));
  });

  it('a design outside the project folder, or none, writes to the project folder', async () => {
    for (const design of [join(base, 'out'), null]) {
      const f = rootedFiles(root, { beside: () => design });
      expect(f.full!('a.png')).toBe(join(root, 'a.png'));
    }
  });

  it('after a save under a new folder the next picture goes there', async () => {
    let design = ship;
    const f = rootedFiles(root, { beside: () => design });
    design = join(root, 'run 3');
    await f.write('a.png', new Uint8Array([1]));
    expect(existsSync(join(root, 'run 3', 'a.png'))).toBe(true);
  });

  it('a file that is only in the project folder is still read', async () => {
    writeFileSync(join(root, 'only.txt'), 'project');
    const f = rootedFiles(root, { beside: () => ship });
    expect(await text(f, 'only.txt')).toBe('project');
    expect(await text(f, 'refs/top.png')).toBe('beside');
    writeFileSync(join(ship, 'only.txt'), 'design');
    expect(await text(f, 'only.txt')).toBe('design');
  });

  it('names both folders when neither has it, and only the project folder with no design', async () => {
    const both = await rootedFiles(root, { beside: () => ship }).read('no.png').catch((e: Error) => e.message);
    expect(both).toBe(`there is no file no.png in the open design's folder ${ship} or in the project folder ${root}`);
    expect(await rootedFiles(root, { beside: () => null }).read('no.png').catch((e: Error) => e.message)).toBe(`there is no file no.png in the project folder ${root}`);
  });

  it('reaches nothing new: beside a design outside the project, only what its permission takes in', async () => {
    const out = join(base, 'out');
    const f = rootedFiles(root, { beside: () => out });
    f.allow(join(out, 'Ship.SoH'));
    await expect(f.read('secret.txt')).rejects.toThrow(`in the project folder ${root}`);
    expect(await text(f, 'textures/a.png')).toBe('texture');
    await expect(rootedFiles(root, { beside: () => ship }).read('../../out/secret.txt')).rejects.toThrow(/outside the project folder/);
    // Nor for a write: from the design's folder, `..` leads no further than the allowed places.
    await expect(rootedFiles(root, { beside: () => ship }).write('../../out/x.png', new Uint8Array([1]))).rejects.toThrow(/outside the project folder/);
    await expect(rootedFiles(root, { beside: () => out }).write('../x.png', new Uint8Array([1]))).rejects.toThrow(/outside the project folder/);
  });
});
