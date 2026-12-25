// SPDX-License-Identifier: MIT
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { type ListFs, listDesigns, listRecovered } from '../src/main/project';
import { sampleBytes } from './helpers/sample';

describe('project', () => {
  let root: string;
  const put = (rel: string) => {
    mkdirSync(dirname(join(root, rel)), { recursive: true });
    writeFileSync(join(root, rel), 'x');
  };
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'drydock-project-'));
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  it('lists designs whatever the case of .soh, with spaces and accents', async () => {
    for (const f of ['A.SoH', 'b.soh', 'sub/Ç d.SOH', 'notes.txt', '.git/x.SoH', 'node_modules/y.SoH']) put(f);
    expect(await listDesigns(root)).toEqual(['A.SoH', 'b.soh', 'sub/Ç d.SOH']);
  });

  it('leaves out designs whose name starts with a dot, and folders that do (the page may not open them)', async () => {
    for (const f of ['A.SoH', '.Old.SoH', 'sub/.hidden.soh', 'sub/B.SoH', '.git/x.SoH', 'sub/.cache/y.SoH']) put(f);
    expect(await listDesigns(root)).toEqual(['A.SoH', 'sub/B.SoH']);
  });

  it('goes six levels deep and no further', async () => {
    put('1/2/3/4/5/six.SoH');
    put('1/2/3/4/5/6/seven.SoH');
    expect(await listDesigns(root)).toEqual(['1/2/3/4/5/six.SoH']);
  });

  it('stops after 2000 entries', async () => {
    for (let i = 0; i < 2100; i++) put(`d${String(i).padStart(4, '0')}.SoH`);
    expect((await listDesigns(root)).length).toBe(2000);
  });

  it('a missing folder lists nothing', async () => {
    expect(await listDesigns(join(root, 'gone'))).toEqual([]);
    expect(await listRecovered(join(root, 'gone'))).toEqual([]);
  });

  it('recovery copies are not listed as designs, and unsaved ones are listed as recovered', async () => {
    const sample = sampleBytes();
    for (const f of ['A.SoH', 'A.recovery.SoH', 'Untitled (unsaved).recovery.SoH']) writeFileSync(join(root, f), sample);
    expect(await listDesigns(root)).toEqual(['A.SoH']); expect(await listRecovered(root)).toEqual(['Untitled (unsaved).recovery.SoH']);
    // only the project folder's own files, in any case of the extension, sorted; a deeper one is not the project's
    for (const f of ['Probe (unsaved 2).RECOVERY.soh', 'B (unsaved).recovery.drydock.json', 'sub/C (unsaved).recovery.SoH']) put(f);
    expect(await listDesigns(root)).toEqual(['A.SoH']);
    expect(await listRecovered(root)).toEqual(['Probe (unsaved 2).RECOVERY.soh', 'Untitled (unsaved).recovery.SoH']);
  });

  // OneDrive can't be made here, so a fake file system stands in: the listing calls each entry a link (as libuv does
  // for any entry with a reparse point) and lstat says what it is.
  const fakeFs = (entries: Record<string, { name: string; lstat: 'file' | 'dir' | 'link' }[]>): ListFs => {
    const kind = new Map<string, 'file' | 'dir' | 'link'>();
    for (const [dir, list] of Object.entries(entries)) for (const e of list) kind.set(join(dir, e.name), e.lstat);
    const stats = (k: 'file' | 'dir' | 'link' | undefined) => ({
      isFile: () => k === 'file',
      isDirectory: () => k === 'dir',
      isSymbolicLink: () => k === 'link',
    });
    return {
      opendir: async (dir: string) => {
        const list = entries[dir];
        if (!list) throw Object.assign(new Error('ENOENT'), { code: 'ENOENT' });
        return (async function* () {
          for (const e of list) yield { name: e.name, ...stats('link') };
        })();
      },
      lstat: async (path: string) => stats(kind.get(path)),
    };
  };

  it('on Windows, an entry the listing calls a link but lstat calls a file or folder is listed (OneDrive)', async () => {
    const r = join('X:', 'proj');
    const fs = fakeFs({
      [r]: [
        { name: 'Cloud.SoH', lstat: 'file' },
        { name: 'cloudfolder', lstat: 'dir' },
        { name: 'linked', lstat: 'link' },
        { name: 'Near.SoH', lstat: 'link' },
      ],
      [join(r, 'cloudfolder')]: [{ name: 'Inner.SoH', lstat: 'file' }],
      [join(r, 'linked')]: [{ name: 'Far.SoH', lstat: 'file' }],
    });
    expect(await listDesigns(r, fs, 'win32')).toEqual(['Cloud.SoH', 'cloudfolder/Inner.SoH']);
  });

  it.skipIf(process.platform !== 'win32')('does not follow junctions', async () => {
    const out = mkdtempSync(join(tmpdir(), 'drydock-project-out-'));
    try {
      writeFileSync(join(out, 'Far.SoH'), 'x');
      symlinkSync(out, join(root, 'linked'), 'junction');
      put('Real.SoH');
      expect(await listDesigns(root)).toEqual(['Real.SoH']);
    } finally {
      rmSync(out, { recursive: true, force: true });
    }
  });

  it.skipIf(process.platform === 'win32')('does not follow links', async () => {
    const out = mkdtempSync(join(tmpdir(), 'drydock-project-out-'));
    try {
      writeFileSync(join(out, 'Far.SoH'), 'x');
      symlinkSync(out, join(root, 'linked'));
      symlinkSync(join(out, 'Far.SoH'), join(root, 'Near.SoH'));
      put('Real.SoH');
      expect(await listDesigns(root)).toEqual(['Real.SoH']);
    } finally {
      rmSync(out, { recursive: true, force: true });
    }
  });
});
