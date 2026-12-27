// SPDX-License-Identifier: MIT
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { rootedFiles } from '@drydock-soh/tools';
import { WindowFiles } from '../src/main/window-files';
import { TEXT } from '../src/shared/text';

const throwsOf = (fn: () => void): boolean => {
  try {
    fn();
    return false;
  } catch {
    return true;
  }
};

describe('window files', () => {
  let base: string;
  let root: string;
  let outside: string;
  let outside2: string;
  let grants: string[];
  let workerTold: { root: string | null; allow: string[]; hint: string }[];
  const tellWorker = (root: string | null, allow: string[], hint: string): void => void workerTold.push({ root, allow: [...allow], hint });
  const grant = (f: string): void => void grants.push(f);
  const wfs = new Map<number, WindowFiles>();
  const wf = (id: number): WindowFiles => {
    let w = wfs.get(id);
    if (!w) wfs.set(id, (w = new WindowFiles({ tellWorker, grant })));
    return w;
  };

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-window-files-'));
    root = join(base, 'project');
    mkdirSync(root);
    mkdirSync(join(base, 'elsewhere'));
    writeFileSync(join(root, 'A.SoH'), 'a');
    outside = join(base, 'elsewhere', 'Ref.SoH');
    outside2 = join(base, 'elsewhere', 'Other.SoH');
    writeFileSync(outside, 'r');
    writeFileSync(outside2, 'o');
    grants = [];
    workerTold = [];
    wfs.clear();
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  it('with no project folder only allowed files pass', () => {
    const w = new WindowFiles({ tellWorker, grant });
    w.setProject(null);
    expect(() => w.files.check(join(root, 'A.SoH'))).toThrow();
    w.allow(join(root, 'A.SoH'));
    expect(() => w.files.check(join(root, 'A.SoH'))).not.toThrow();
    // No folder at all: the worker is told root null, and the hint says how to get a project.
    expect(w.base).toBeNull();
    expect(workerTold.at(-1)!.root).toBeNull();
    expect(workerTold.at(-1)!.hint).toBe(TEXT.claude.noProjectHint);
    expect(() => w.files.check('A.SoH')).toThrow(/relative/);
    expect(grants).toContain(join(root, 'A.SoH'));
  });

  it('a pick in the open dialog or Save As is allowed for Claude, and main and the worker agree', () => {
    const w = wf(2);
    w.setProject(root);
    w.allow(outside);
    expect(grants).toContain(outside);
    const told = workerTold.at(-1)!;
    expect(told.root).toBe(root);
    expect(w.base).toBe(root);
    const worker = rootedFiles(told.root, { outsideHint: told.hint });
    for (const f of told.allow) worker.allow(f);
    for (const p of [join(root, 'A.SoH'), outside, outside2]) expect(throwsOf(() => w.files.check(p))).toBe(throwsOf(() => worker.check(p)));
    // files.allow is allow: requestFileWith's yes reaches the grants and the worker.
    w.files.allow(outside2);
    expect(grants).toContain(outside2);
    expect(workerTold.at(-1)!.allow).toContain(outside2);
    expect(() => w.files.check(outside2)).not.toThrow();
  });

  it('a project folder that is gone refuses in plain words and names no folder', () => {
    const gone = join(base, 'gone');
    const w = wf(4);
    w.setProject(gone);
    let said = '';
    try {
      w.files.check(join(root, 'A.SoH'));
    } catch (e) {
      said = (e as Error).message;
    }
    expect(said).toBe(TEXT.claude.projectMissing);
  });
});

describe("a window with no tab: open_design's rule", () => {
  let base: string;
  let root: string;
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-window-files-empty-'));
    root = join(base, 'project');
    mkdirSync(root);
    mkdirSync(join(base, 'elsewhere'));
    writeFileSync(join(root, 'A.SoH'), 'a');
    writeFileSync(join(base, 'elsewhere', 'B.SoH'), 'b');
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  const refusalOf = (fn: () => void): string => {
    try {
      fn();
    } catch (e) {
      return (e as Error).message;
    }
    throw new Error('not refused');
  };

  it("lets the window's project through, and every refusal says to call new_design first or ask for File › Open, never request_file_access", () => {
    const w = WindowFiles.forEmptyWindow(root);
    expect(w.base).toBe(root);
    expect(() => w.files.check(join(root, 'A.SoH'))).not.toThrow();
    const none = WindowFiles.forEmptyWindow(null);
    expect(none.base).toBeNull();
    for (const said of [
      refusalOf(() => w.files.check(join(base, 'elsewhere', 'B.SoH'))),
      refusalOf(() => none.files.check(join(base, 'elsewhere', 'B.SoH'))),
      refusalOf(() => none.files.check('B.SoH')),
    ]) {
      expect(said).toContain(TEXT.claude.emptyHint);
      expect(said).not.toContain('request_file_access');
    }
  });

  it("a relative path is taken from the open design's folder, and a file that isn't there is looked for in the project folder", async () => {
    const run = join(root, 'run 2');
    mkdirSync(run);
    writeFileSync(join(run, 'Kit.SoH'), 'kit');
    let design: string | null = null;
    const w = new WindowFiles({ tellWorker: () => undefined, grant: () => undefined, design: () => design });
    w.setProject(root);
    // With nowhere else to look it stays the project folder's, where the open says that it isn't there.
    expect(await w.files.locate!('Kit.SoH')).toBe(join(root, 'Kit.SoH'));
    design = join(run, 'Ship.SoH');
    expect(await w.files.locate!('Kit.SoH')).toBe(join(run, 'Kit.SoH'));
    expect(await w.files.locate!('A.SoH')).toBe(join(root, 'A.SoH'));
    await expect(w.files.locate!('no.SoH')).rejects.toThrow(run);
    expect(w.files.full!('new.png')).toBe(join(run, 'new.png'));
    writeFileSync(join(run, 'A.SoH'), 'own');
    expect(await w.files.locate!('A.SoH')).toBe(join(run, 'A.SoH'));
    design = join(base, 'elsewhere', 'Ship.SoH');
    expect(await w.files.locate!('B.SoH')).toBe(join(root, 'B.SoH'));
  });
});
