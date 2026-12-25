// SPDX-License-Identifier: MIT
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { PathGrants, samePath } from '../src/main/grants';

describe('grants', () => {
  let base: string;
  let root: string;
  let g: PathGrants;
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-grants-'));
    root = join(base, 'project');
    mkdirSync(join(root, 'ships'), { recursive: true });
    writeFileSync(join(root, 'ships', 'A.SoH'), 'x');
    g = new PathGrants();
    g.setProject(root);
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  it('the project root and files under it may be written; outside may not', async () => {
    expect(g.project).toBe(root);
    expect(await g.mayWrite(join(root, 'ships', 'A.SoH'))).toBe(true);
    expect(await g.mayRead(join(root, 'ships', 'A.SoH'))).toBe(true);
    expect(await g.mayWrite(join(root, 'ships', 'New.SoH'))).toBe(true);
    expect(await g.mayWrite(join(root, 'new folder', 'deeper', 'New.SoH'))).toBe(true);
    // The folder itself is not a file the page reads.
    expect(await g.mayRead(root)).toBe(false);
    expect(await g.mayWrite(join(root, '..', 'B.SoH'))).toBe(false);
    expect(await g.mayWrite(join(root, 'ships', '..', '..', 'B.SoH'))).toBe(false);
    expect(await g.mayWrite(join(`${root}-other`, 'B.SoH'))).toBe(false);
    expect(await g.mayRead('relative/A.SoH')).toBe(false);
    expect(await g.mayRead('')).toBe(false);
  });

  describe('in the project the page reaches designs only', () => {
    it('a file not ending .soh is refused, to read and to write', async () => {
      writeFileSync(join(root, 'notes.txt'), 'n');
      expect(await g.mayRead(join(root, 'notes.txt'))).toBe(false);
      expect(await g.mayWrite(join(root, 'foo.txt'))).toBe(false);
      expect(await g.mayWrite(join(root, 'ships', 'A.SoH.bak'))).toBe(false);
      expect(await g.mayWrite(join(root, 'Startup', 'run.lnk'))).toBe(false);
      // .soh in any case is a design.
      expect(await g.mayWrite(join(root, 'ships', 'New.SOH'))).toBe(true);
      expect(await g.mayWrite(join(root, 'ships', 'new.soh'))).toBe(true);
    });

    it('nothing inside a folder whose name starts with a dot', async () => {
      mkdirSync(join(root, '.ssh'));
      writeFileSync(join(root, '.ssh', 'x'), 'key');
      writeFileSync(join(root, '.ssh', 'x.SoH'), 'key');
      expect(await g.mayRead(join(root, '.ssh', 'x'))).toBe(false);
      expect(await g.mayRead(join(root, '.ssh', 'x.SoH'))).toBe(false);
      expect(await g.mayWrite(join(root, '.git', 'hooks', 'pre-commit.SoH'))).toBe(false);
      expect(await g.mayWrite(join(root, '.Ship.SoH.drydock-tmp'))).toBe(false);
    });

    it.skipIf(process.platform !== 'win32')('a name with a colon past the drive letter is refused (alternate data streams)', async () => {
      writeFileSync(join(root, 'notes.txt'), 'n');
      expect(await g.mayRead(join(root, 'notes.txt:x.soh'))).toBe(false);
      expect(await g.mayWrite(join(root, 'ships', 'A.SoH:stream.SoH'))).toBe(false);
      expect(await g.mayWrite(join(root, 'ships:x', 'New.SoH'))).toBe(false);
      expect(await g.mayWrite(join(root, 'ships', 'New.SoH'))).toBe(true);
    });

    it('a folder named like a design is refused', async () => {
      mkdirSync(join(root, 'Folder.SoH'));
      expect(await g.mayRead(join(root, 'Folder.SoH'))).toBe(false);
      expect(await g.mayWrite(join(root, 'Folder.SoH'))).toBe(false);
    });

    it.skipIf(process.platform === 'win32')('a FIFO named like a design is refused (reading one would wait forever)', async () => {
      execFileSync('mkfifo', [join(root, 'Pipe.SoH')]);
      expect(await g.mayRead(join(root, 'Pipe.SoH'))).toBe(false);
      expect(await g.mayWrite(join(root, 'Pipe.SoH'))).toBe(false);
    });

    it("a design's .drydock.json beside it is allowed; one with no design beside it is not", async () => {
      expect(await g.mayWrite(join(root, 'ships', 'A.drydock.json'))).toBe(true);
      writeFileSync(join(root, 'ships', 'A.drydock.json'), '{}');
      expect(await g.mayRead(join(root, 'ships', 'A.drydock.json'))).toBe(true);
      expect(await g.mayWrite(join(root, 'ships', 'B.drydock.json'))).toBe(false);
      expect(await g.mayWrite(join(root, 'ships', 'A.json'))).toBe(false);
    });

    it('a file the user picked in a dialog is allowed whatever its name', async () => {
      g.grantFile(join(root, 'notes.txt'));
      expect(await g.mayWrite(join(root, 'notes.txt'))).toBe(true);
    });
  });

  it('no project allows nothing, and a new project replaces the old', async () => {
    g.setProject(null);
    expect(g.project).toBeNull();
    expect(await g.mayRead(join(root, 'ships', 'A.SoH'))).toBe(false);
    g.setProject(join(root, 'ships'));
    expect(await g.mayRead(join(root, 'ships', 'A.SoH'))).toBe(true);
    expect(await g.mayRead(join(root, 'other.SoH'))).toBe(false);
  });

  it('a granted file is allowed alone, not its folder', async () => {
    const x = join(base, 'x');
    mkdirSync(x);
    writeFileSync(join(x, 'A.SoH'), 'a');
    writeFileSync(join(x, 'B.SoH'), 'b');
    g.grantFile(join(x, 'A.SoH'));
    expect(await g.mayRead(join(x, 'A.SoH'))).toBe(true);
    expect(await g.mayWrite(join(x, 'A.SoH'))).toBe(true);
    expect(await g.mayRead(join(x, 'B.SoH'))).toBe(false);
    expect(await g.mayWrite(x)).toBe(false);
    // A Save As target that doesn't exist yet can be granted too.
    g.grantFile(join(x, 'C.SoH'));
    expect(await g.mayWrite(join(x, 'C.SoH'))).toBe(true);
    // The grant outlives a change of project.
    g.setProject(null);
    expect(await g.mayRead(join(x, 'A.SoH'))).toBe(true);
  });

  it('a network or device path is refused unless granted', async () => {
    expect(await g.mayRead('\\\\host\\share\\A.SoH')).toBe(false);
    expect(await g.mayRead('//host/share/A.SoH')).toBe(false);
    expect(await g.mayRead('\\\\?\\C:\\A.SoH')).toBe(false);
    expect(await g.mayRead('\\\\.\\COM1')).toBe(false);
  });

  it.skipIf(process.platform !== 'win32')('a Windows device name in the project is refused', async () => {
    expect(await g.mayWrite(join(root, 'nul.SoH'))).toBe(false);
    expect(await g.mayWrite(join(root, 'ships', 'CON'))).toBe(false);
  });

  it.skipIf(process.platform === 'win32')('a link out of the project is refused', async () => {
    const out = join(base, 'outside');
    mkdirSync(out);
    writeFileSync(join(out, 'B.SoH'), 'b');
    symlinkSync(out, join(root, 'link'));
    symlinkSync(join(out, 'B.SoH'), join(root, 'B.SoH'));
    symlinkSync(join(base, 'gone'), join(root, 'dangling'));
    expect(await g.mayRead(join(root, 'link', 'B.SoH'))).toBe(false);
    expect(await g.mayWrite(join(root, 'link', 'New.SoH'))).toBe(false);
    expect(await g.mayRead(join(root, 'B.SoH'))).toBe(false);
    expect(await g.mayWrite(join(root, 'dangling'))).toBe(false);
    // A link inside the project that stays inside is fine.
    symlinkSync(join(root, 'ships'), join(root, 'alias'));
    expect(await g.mayRead(join(root, 'alias', 'A.SoH'))).toBe(true);
  });

  // Windows lets anyone make a junction (a folder link), so the link case is tested there too.
  it.skipIf(process.platform !== 'win32')('a junction out of the project is refused', async () => {
    const out = join(base, 'outside');
    mkdirSync(out);
    writeFileSync(join(out, 'B.SoH'), 'b');
    symlinkSync(out, join(root, 'link'), 'junction');
    expect(await g.mayRead(join(root, 'link', 'B.SoH'))).toBe(false);
    expect(await g.mayWrite(join(root, 'link', 'New.SoH'))).toBe(false);
    symlinkSync(join(root, 'ships'), join(root, 'alias'), 'junction');
    expect(await g.mayRead(join(root, 'alias', 'A.SoH'))).toBe(true);
  });

  it('samePath ignores case on Windows only', () => {
    expect(samePath('C:/a/Ship.SoH', 'c:/A/ship.soh', 'win32')).toBe(true);
    expect(samePath('C:\\a\\b\\..\\Ship.SoH', 'c:/a/ship.soh', 'win32')).toBe(true);
    expect(samePath('/a/Ship.SoH', '/a/ship.SoH', 'linux')).toBe(false);
    expect(samePath('/a/b/../Ship.SoH', '/a/Ship.SoH', 'linux')).toBe(true);
    expect(samePath('/a/Ship.SoH', '/a/Other.SoH', 'win32')).toBe(false);
  });
});
