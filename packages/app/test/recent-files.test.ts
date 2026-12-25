// SPDX-License-Identifier: MIT
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { noteRecent, recentShown } from '../src/main/recent-files';

describe('recent files', () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'drydock-recent-'));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  it('noteRecent puts the path first, once, and trims to count; on win32 another case of the same path is one entry', () => {
    expect(noteRecent(['/a/B.SoH', '/a/C.SoH'], '/a/D.SoH', 3, 'linux')).toEqual(['/a/D.SoH', '/a/B.SoH', '/a/C.SoH']);
    expect(noteRecent(['/a/B.SoH', '/a/C.SoH', '/a/D.SoH'], '/a/C.SoH', 3, 'linux')).toEqual(['/a/C.SoH', '/a/B.SoH', '/a/D.SoH']);
    expect(noteRecent(['/a/B.SoH', '/a/C.SoH', '/a/D.SoH'], '/a/E.SoH', 3, 'linux')).toEqual(['/a/E.SoH', '/a/B.SoH', '/a/C.SoH']);
    // Case matters on Linux, and not on Windows, where a slash either way is the same place too.
    expect(noteRecent(['/a/b.soh'], '/a/B.SoH', 5, 'linux')).toEqual(['/a/B.SoH', '/a/b.soh']);
    expect(noteRecent(['C:\\Ships\\a.SoH', 'C:\\Ships\\b.SoH'], 'c:/ships/A.soh', 5, 'win32')).toEqual(['c:/ships/A.soh', 'C:\\Ships\\b.SoH']);
    // A list already holding a duplicate comes out with one.
    expect(noteRecent(['C:\\S\\a.SoH', 'c:\\s\\A.SoH'], 'C:\\S\\z.SoH', 5, 'win32')).toEqual(['C:\\S\\z.SoH', 'C:\\S\\a.SoH']);
  });

  it('recentShown leaves out missing files and keeps the rest in order', () => {
    const a = join(dir, 'Alpha.SoH');
    const b = join(dir, 'Beta.soh');
    const gone = join(dir, 'Gone.SoH');
    writeFileSync(a, 'x');
    writeFileSync(b, 'x');
    const exists = (p: string): boolean => p !== gone && (p === a || p === b);
    const r = recentShown([b, gone, a], exists);
    expect(r.shown).toEqual([
      { name: 'Beta', path: b, folder: dir, tip: b },
      { name: 'Alpha', path: a, folder: dir, tip: a },
    ]);
    expect(r.keep).toEqual([b, a]);
    // Nothing missing: the same list is kept.
    expect(recentShown([a], exists).keep).toEqual([a]);
    expect(recentShown([], exists)).toEqual({ shown: [], keep: [] });
  });

  it('recentShown shows the home folder as ~, in the folder and the tooltip, and keeps the full path to open by', () => {
    const all = (): boolean => true;
    const home = join(dir, 'home');
    const inside = join(home, 'Documents', 'Ships', 'A.SoH');
    const direct = join(home, 'B.SoH');
    const near = `${home}2`; // starts with the home folder's text, but is another folder
    const outside = join(dir, 'elsewhere', 'C.SoH');
    const r = recentShown([inside, direct, join(near, 'D.SoH'), outside], all, home, process.platform).shown;
    expect(r.map((f) => f.folder)).toEqual([join('~', 'Documents', 'Ships'), '~', near, join(dir, 'elsewhere')]);
    expect(r.map((f) => f.path)).toEqual([inside, direct, join(near, 'D.SoH'), outside]);
    expect(r.map((f) => f.tip)).toEqual([join('~', 'Documents', 'Ships', 'A.SoH'), join('~', 'B.SoH'), join(near, 'D.SoH'), outside]);
    expect(r.map((f) => `${f.folder}\n${f.tip}`).join('\n')).not.toContain(home + sep);
    // Windows ignores case in the home folder; another system does not.
    expect(recentShown(['C:\\Users\\Pat\\Docs\\A.SoH'], all, 'c:\\users\\pat', 'win32').shown[0]!.folder).toBe('~\\Docs');
    expect(recentShown(['/home/Pat/d/A.SoH'], all, '/home/pat', 'linux').shown[0]!.folder).toBe('/home/Pat/d');
    expect(recentShown(['/home/pat/d/A.SoH'], all, '/home/pat', 'linux').shown[0]!.folder).toBe('~/d');
    expect(recentShown(['/home/pat/d/A.SoH'], all, '/home/pat', 'linux').shown[0]).toEqual({ name: 'A', path: '/home/pat/d/A.SoH', folder: '~/d', tip: '~/d/A.SoH' });
    expect(recentShown(['C:\\Users\\Pat\\Docs\\A.SoH'], all, 'C:\\Users\\Pat', 'win32').shown[0]).toEqual({ name: 'A', path: 'C:\\Users\\Pat\\Docs\\A.SoH', folder: '~\\Docs', tip: '~\\Docs\\A.SoH' });
  });
});
