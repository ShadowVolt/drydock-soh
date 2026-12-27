// SPDX-License-Identifier: MIT
// The Session and the design lifecycle tools: new_design, open_design, save_design, undo, redo, history.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { addRoom, commandOf, commandOfCompanionEdit, EMPTY_COMPANION, loadDesign, setPartName, newReferencePlane, PART_TYPES, newDesign, saveDesign, setDesignProperties, withCursor, writeCompanion } from '@drydock-soh/core/api';
// Test setup only: the curated api refuses to make a building (that is what is under test), so the building file is
// written by the core below it.
import { buildingFile } from '../../../tools/test/designs';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { fileTools } from '../src/tools/file';
import type { ToolDef } from '../src/tool';
import { textInside } from './helpers/inside';
import { rooted } from './helpers/rooted';

/** When set, link fails with this code, as a drive with no hard links does. */
const noLink = vi.hoisted(() => ({ code: null as string | null }));
vi.mock('node:fs/promises', async (importOriginal) => {
  const real = await importOriginal<typeof import('node:fs/promises')>();
  return {
    ...real,
    link: async (from: string, to: string) => {
      if (noLink.code !== null) throw Object.assign(new Error(`${noLink.code}: link failed`), { code: noLink.code });
      return real.link(from, to);
    },
  };
});

let base: string;
let root: string;

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-tools-'));
  root = join(base, 'project');
  mkdirSync(root);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const tool = (name: string): ToolDef => {
  const t = fileTools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => tool(name).handler(s, input);
const session = (): Session => {
  const s: Session = new Session(rootedFiles(root, { beside: () => s.designFolder() }));
  s.projectRoot = root;
  return s;
};

async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** A spacecraft saved into the project folder as `name`, and its bytes. */
function spacecraft(name: string): Uint8Array {
  const bytes = saveDesign(newDesign('spacecraft', 'Tender'));
  writeFileSync(join(root, name), bytes);
  return bytes;
}

const room = addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' });

describe('the file tools', () => {
  it('are the six lifecycle tools, each with an object schema', () => {
    expect(fileTools.map((t) => t.name).sort()).toEqual(['history', 'new_design', 'open_design', 'redo', 'save_design', 'undo']);
    for (const t of fileTools) {
      expect(t.inputSchema.type).toBe('object');
      expect(t.description.length).toBeGreaterThan(20);
    }
  });

  it('refuse a building with the api\'s building message, and leave nothing open (Review Focus 5)', async () => {
    writeFileSync(join(root, 'Hangar.SoH'), buildingFile('Hangar'));
    const s = session();
    const msg = await refusal(call(s, 'open_design', { path: 'Hangar.SoH' }));
    expect(msg).toMatch(/^loadDesign: this tool doesn't support buildings yet/);
    expect(s.doc).toBeNull();
    expect(s.path).toBeNull();
    expect(s.lastProblems).toEqual([]);
  });

  it('refuse to open or save outside the project folder, naming it (Review Focus 1)', async () => {
    writeFileSync(join(base, 'Away.SoH'), saveDesign(newDesign('spacecraft')));
    const s = session();
    expect(await refusal(call(s, 'open_design', { path: join('..', 'Away.SoH') }))).toContain(root);
    expect(await refusal(call(s, 'open_design', { path: join(base, 'Away.SoH') }))).toContain(root);
    expect(s.doc).toBeNull();
    await call(s, 'new_design', {});
    expect(await refusal(call(s, 'save_design', { path: join(base, 'Saved.SoH') }))).toContain(root);
    expect(existsSync(join(base, 'Saved.SoH'))).toBe(false);
  });

  it("save_design counts a relative path from the project folder: a new design's, saved twice, and one beside the file it has", async () => {
    const s = session();
    await call(s, 'new_design', {});
    const file = join(root, 'sub', 'x.SoH');
    expect((await call(s, 'save_design', { path: 'sub/x.SoH' })).text).toContain(file);
    expect((await call(s, 'save_design')).text).toContain(file);
    expect(s.path).toBe(file);
    await call(s, 'save_design', { path: 'sub/y.SoH' });
    expect(s.path).toBe(join(root, 'sub', 'y.SoH'));
    expect(existsSync(join(root, 'sub', 'sub'))).toBe(false);
  });

  it('the same relative path opens and saves the same file, whatever ship is open', async () => {
    mkdirSync(join(root, 'ships', 'n'), { recursive: true });
    spacecraft(join('ships', 'n', 'N.SoH'));
    const s = session();
    await call(s, 'open_design', { path: 'ships/n/N.SoH' });
    const m = join(root, 'ships', 'm', 'M.SoH');
    for (let n = 0; n < 2; n++) {
      expect((await call(s, 'save_design', { path: 'ships/m/M.SoH' })).text).toContain(m);
      expect(s.path).toBe(m);
    }
    await call(s, 'open_design', { path: 'ships/n/N.SoH' });
    expect(s.path).toBe(join(root, 'ships', 'n', 'N.SoH'));
    await call(s, 'open_design', { path: 'ships/m/M.SoH' });
    expect(s.path).toBe(m);
    // A name alone is a file of the project folder, not one beside the ship.
    expect(await refusal(call(s, 'open_design', { path: 'M.SoH' }))).toContain(join(root, 'M.SoH'));
    await call(s, 'save_design', { path: 'Top.SoH', copy: true });
    expect(existsSync(join(root, 'Top.SoH'))).toBe(true);
    expect(existsSync(join(root, 'ships', 'n', 'ships')) || existsSync(join(root, 'ships', 'm', 'ships'))).toBe(false);
  });

  it('open, edit, undo, save: the bytes are saveDesign of the reopened design, and the file as it was', async () => {
    const original = spacecraft('Tender.SoH');
    const s = session();
    const opened = await call(s, 'open_design', { path: 'Tender.SoH' });
    expect(opened.text).toContain('Tender');
    expect(s.path).toBe(join(root, 'Tender.SoH'));

    const edited = await s.edit('build the hold', [room, setDesignProperties({ name: 'Renamed' })]);
    expect(edited.delta).toBeDefined();
    expect(s.doc!.design.name).toBe('Renamed');
    expect(s.doc!.undoLabel).toBe('build the hold');

    const undone = await call(s, 'undo');
    expect(undone.text).toContain('build the hold');
    expect(s.doc!.design.name).toBe('Tender');

    await call(s, 'save_design', { path: join('out', 'Copy.SoH') });
    expect(s.path).toBe(join(root, 'out', 'Copy.SoH'));
    const saved = new Uint8Array(readFileSync(join(root, 'out', 'Copy.SoH')));
    expect(saved).toEqual(saveDesign(loadDesign(saved)));
    expect(saved).toEqual(original);
  });

  it('edit re-checks and reports the delta against the last check, then makes that the baseline', async () => {
    const s = session();
    await call(s, 'new_design', { name: 'Skiff' });
    const before = s.lastProblems.length;
    const r = await s.edit('add a room', [room]);
    expect(r.changed!.length).toBeGreaterThan(0);
    expect(r.changed!.every((id) => s.doc!.part(id))).toBe(true);
    expect(r.delta!.added.length + r.delta!.unchanged).toBe(s.lastProblems.length);
    expect(r.delta!.resolved.length + r.delta!.unchanged).toBe(before);
    expect(r.text).toContain('add a room');
    // Undoing goes back to the first check's problems, by the delta too.
    const u = await call(s, 'undo');
    expect(u.delta!.resolved.length).toBe(r.delta!.added.length);
    expect(u.delta!.added.length).toBe(r.delta!.resolved.length);
    expect(s.lastProblems.length).toBe(before);
  });

  it('a refused edit leaves the design, its history and the baseline as they were', async () => {
    const s = session();
    await call(s, 'new_design', {});
    const design = s.doc!.design;
    const problems = s.lastProblems;
    await expect(s.edit('bad', [room, { op: 'deletePart', args: [99999] }])).rejects.toThrow(/^edit 2 \(deletePart\)/);
    expect(s.doc!.design).toBe(design);
    expect(s.doc!.canUndo).toBe(false);
    expect(s.lastProblems).toBe(problems);
  });

  it('redo brings an undone step back; history names the next undo and redo', async () => {
    const s = session();
    await call(s, 'new_design', {});
    expect((await call(s, 'history')).text).toMatch(/nothing to undo/i);
    await s.edit('add a room', [room]);
    await call(s, 'undo');
    const h = await call(s, 'history');
    expect(h.text).toContain('add a room');
    expect(h.text).toMatch(/redo/i);
    const r = await call(s, 'redo');
    expect(r.text).toContain('add a room');
    expect(s.doc!.undoLabel).toBe('add a room');
    expect((await call(s, 'redo')).text).toMatch(/nothing to redo/i);
  });

  it('save_design without a path saves where the design came from, and needs a path for a new design', async () => {
    spacecraft('Tender.SoH');
    const s = session();
    await call(s, 'open_design', { path: 'Tender.SoH' });
    await s.edit('rename', [setDesignProperties({ name: 'Other' })]);
    await call(s, 'save_design', {});
    expect(loadDesign(new Uint8Array(readFileSync(join(root, 'Tender.SoH')))).name).toBe('Other');

    const t = session();
    await call(t, 'new_design', {});
    expect(await refusal(call(t, 'save_design', {}))).toMatch(/path/);
  });

  it('will not drop unsaved changes when another design is opened or started, unless told to', async () => {
    spacecraft('Tender.SoH');
    const s = session();
    await call(s, 'new_design', {});
    await s.edit('rename', [setDesignProperties({ name: 'Unsaved' })]);
    expect(await refusal(call(s, 'open_design', { path: 'Tender.SoH' }))).toMatch(/unsaved/);
    expect(await refusal(call(s, 'new_design', {}))).toMatch(/unsaved/);
    expect(s.doc!.design.name).toBe('Unsaved');
    await call(s, 'open_design', { path: 'Tender.SoH', discard_changes: true });
    expect(s.doc!.design.name).toBe('Tender');
    // Saved changes are not unsaved.
    await s.edit('rename', [setDesignProperties({ name: 'Kept' })]);
    await call(s, 'save_design', {});
    await call(s, 'new_design', {});
    expect(s.path).toBeNull();
  });

  it('a companion-only edit counts as unsaved, and undoing it back to the saved companion clears it', async () => {
    spacecraft('Tender.SoH');
    const s = session();
    await call(s, 'new_design', {});
    await s.edit('room', [addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]);
    await call(s, 'save_design', { path: 'Held.SoH' });
    expect(s.unsaved).toBe(false);
    const vid = s.doc!.design.parts.find((p) => p.type === PART_TYPES.RoomVoid)!.id;
    s.doc!.apply(commandOfCompanionEdit(setPartName(vid, 'Deck')));
    expect(s.unsaved).toBe(true);
    expect(await refusal(call(s, 'open_design', { path: 'Tender.SoH' }))).toMatch(/unsaved/);
    s.doc!.undo();
    expect(s.unsaved).toBe(false);
  });

  it("Claude's save keeps the 3D cursor the companion file held, and a cursor move doesn't count as unsaved, as in the tab", async () => {
    spacecraft('Ship.SoH');
    writeFileSync(join(root, 'Ship.drydock.json'), writeCompanion(withCursor(EMPTY_COMPANION, [3, -2, 1.5])));
    const s = session();
    await call(s, 'open_design', { path: 'Ship.SoH' });
    expect(s.doc!.cursor).toEqual([3, -2, 1.5]);
    expect(s.unsaved).toBe(false);
    await s.edit('rename', [setDesignProperties({ name: 'Kept' })]);
    await call(s, 'save_design', {});
    const read = (): unknown => JSON.parse(textInside(join(root, 'Ship.SoH'))!).cursor;
    expect(read()).toEqual([3, -2, 1.5]);
    expect(s.unsaved).toBe(false);
    // A cursor moved by hand in the app's worker: the next save writes it.
    s.doc!.setCursor([1, 2, 3]);
    expect(s.unsaved).toBe(false);
    await call(s, 'save_design', {});
    expect(read()).toEqual([1, 2, 3]);
    expect(s.unsaved).toBe(false);
  });

  it("a design opened with no companion file whose only change is the cursor gets one at Claude's save", async () => {
    spacecraft('Bare.SoH');
    const s = session();
    await call(s, 'open_design', { path: 'Bare.SoH' });
    s.doc!.setCursor([0, 4, 0]);
    await call(s, 'save_design', {});
    expect(JSON.parse(textInside(join(root, 'Bare.SoH'))!).cursor).toEqual([0, 4, 0]);
  });

  it('a tool that needs a design says so when none is open', async () => {
    const s = session();
    for (const name of ['save_design', 'undo', 'redo', 'history']) {
      expect(await refusal(call(s, name))).toMatch(/no design is open/i);
    }
    await expect(s.edit('x', [room])).rejects.toThrow(/no design is open/i);
  });

  it('checks its input: unknown fields and wrong types are refused, naming the tool and the field', async () => {
    const s = session();
    expect(await refusal(call(s, 'open_design', {}))).toMatch(/open_design.*path/);
    expect(await refusal(call(s, 'open_design', { path: 3 }))).toMatch(/open_design.*path/);
    expect(await refusal(call(s, 'new_design', { nmae: 'x' }))).toMatch(/new_design.*nmae/);
    expect(await refusal(call(s, 'new_design', 'x'))).toMatch(/new_design/);
  });
});

describe('save_design to another folder copies the pictures (1b-2b Task 16)', () => {
  const A = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1]);
  const B = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 2]);
  const T = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 3]);

  it('copies references/ beside the new file: same bytes kept, other bytes as "side 2.png" with the companion rewritten', async () => {
    mkdirSync(join(root, 'a', 'references'), { recursive: true });
    mkdirSync(join(root, 'a', 'b', 'references'), { recursive: true });
    const d = newDesign('spacecraft', 'Tender');
    writeFileSync(join(root, 'a', 'Ship.SoH'), saveDesign(d));
    writeFileSync(join(root, 'a', 'references', 'side.png'), A);
    writeFileSync(join(root, 'a', 'references', 'top.png'), T);
    writeFileSync(join(root, 'a', 'b', 'references', 'side.png'), B);
    writeFileSync(join(root, 'a', 'b', 'references', 'top.png'), T);
    const side = newReferencePlane(d, EMPTY_COMPANION, 'references/side.png', 'left', 1);
    const top = newReferencePlane(d, { ...EMPTY_COMPANION, references: [side] }, 'references/top.png', 'top', 1);
    writeFileSync(join(root, 'a', 'Ship.drydock.json'), writeCompanion({ ...EMPTY_COMPANION, references: [side, top] }));
    const s = session();
    await call(s, 'open_design', { path: 'a/Ship.SoH' });
    const r = await call(s, 'save_design', { path: 'a/b/Ship.SoH' });
    expect(r.text).toContain(join(root, 'a', 'b', 'Ship.SoH'));
    expect(readFileSync(join(root, 'a', 'b', 'references', 'side 2.png'))).toEqual(Buffer.from(A));
    expect(readFileSync(join(root, 'a', 'b', 'references', 'side.png'))).toEqual(Buffer.from(B));
    expect(existsSync(join(root, 'a', 'b', 'references', 'top 2.png'))).toBe(false);
    const written = JSON.parse(textInside(join(root, 'a', 'b', 'Ship.SoH'))!) as { references: { file: string }[] };
    expect(written.references.map((p) => p.file)).toEqual(['references/side 2.png', 'references/top.png']);
    expect(s.doc!.companion.references.map((p) => p.file)).toEqual(['references/side 2.png', 'references/top.png']);
    expect(rooted(r.text, root)).toMatch(/<root>\/a\/references\/side\.png is now <root>\/a\/b\/references\/side 2\.png/);
    expect(s.unsaved).toBe(false);
    // Saving again where it is now copies nothing more.
    await call(s, 'save_design', {});
    expect(existsSync(join(root, 'a', 'b', 'references', 'side 3.png'))).toBe(false);
  });

  it('the copies are new files written whole: never written over, never through write', async () => {
    mkdirSync(join(root, 'a', 'references'), { recursive: true });
    const d = newDesign('spacecraft', 'Tender');
    writeFileSync(join(root, 'a', 'Ship.SoH'), saveDesign(d));
    writeFileSync(join(root, 'a', 'references', 'side.png'), A);
    const side = newReferencePlane(d, EMPTY_COMPANION, 'references/side.png', 'left', 1);
    writeFileSync(join(root, 'a', 'Ship.drydock.json'), writeCompanion({ ...EMPTY_COMPANION, references: [side] }));
    const base = rootedFiles(root);
    const written: string[] = [];
    const s = new Session({ ...base, write: async (p, b) => (written.push(p), base.write(p, b)), writeNew: (p, b) => base.writeNew(p, b) });
    await call(s, 'open_design', { path: 'a/Ship.SoH' });
    await call(s, 'save_design', { path: 'b/Ship.SoH' });
    expect(readFileSync(join(root, 'b', 'references', 'side.png'))).toEqual(Buffer.from(A));
    expect(written.some((p) => p.includes('references'))).toBe(false);
  });

  it('on a drive that refuses hard links with EISDIR, the copies are still written, by rename', async () => {
    mkdirSync(join(root, 'a', 'references'), { recursive: true });
    const d = newDesign('spacecraft', 'Tender');
    writeFileSync(join(root, 'a', 'Ship.SoH'), saveDesign(d));
    writeFileSync(join(root, 'a', 'references', 'side.png'), A);
    const side = newReferencePlane(d, EMPTY_COMPANION, 'references/side.png', 'left', 1);
    writeFileSync(join(root, 'a', 'Ship.drydock.json'), writeCompanion({ ...EMPTY_COMPANION, references: [side] }));
    const s = session();
    await call(s, 'open_design', { path: 'a/Ship.SoH' });
    noLink.code = 'EISDIR';
    try {
      await call(s, 'save_design', { path: 'b/Ship.SoH' });
    } finally {
      noLink.code = null;
    }
    expect(readFileSync(join(root, 'b', 'references', 'side.png'))).toEqual(Buffer.from(A));
  });

  it('a picture that is missing is named in the answer, and the save still happens', async () => {
    mkdirSync(join(root, 'a'), { recursive: true });
    const d = newDesign('spacecraft', 'Tender');
    writeFileSync(join(root, 'a', 'Ship.SoH'), saveDesign(d));
    const side = newReferencePlane(d, EMPTY_COMPANION, 'references/side.png', 'left', 1);
    writeFileSync(join(root, 'a', 'Ship.drydock.json'), writeCompanion({ ...EMPTY_COMPANION, references: [side] }));
    const s = session();
    await call(s, 'open_design', { path: 'a/Ship.SoH' });
    const r = await call(s, 'save_design', { path: 'c/Ship.SoH' });
    expect(existsSync(join(root, 'c', 'Ship.SoH'))).toBe(true);
    expect(r.text).toContain(join(root, 'c', 'Ship.SoH'));
    expect(r.text).toContain(`${join(root, 'a', 'references', 'side.png')} wasn't copied beside the new file: there is no file ${join(root, 'a', 'references', 'side.png')}`);
  });
});

describe("save_design and the files that are the design's own", () => {
  const at = (f: string): string => join(root, f);
  const rename = (s: Session, name: string): unknown => s.requireDoc('t').apply(commandOf(setDesignProperties({ name })));

  it('saves back over an earlier file of its own, and refuses one another program changed since', async () => {
    spacecraft('A.SoH');
    const s = session();
    await call(s, 'open_design', { path: 'A.SoH' });
    await call(s, 'save_design', { path: 'A 2.SoH' });
    rename(s, 'Two');
    await call(s, 'save_design', { path: 'A.SoH' });
    writeFileSync(at('A 2.SoH'), 'theirs');
    expect(await refusal(call(s, 'save_design', { path: 'A 2.SoH' }) as Promise<unknown>)).toMatch(/A 2\.SoH was changed outside Drydock/);
    expect(readFileSync(at('A 2.SoH'), 'utf8')).toBe('theirs');
  });

  it("refuses a file that was never the design's until told to replace it", async () => {
    spacecraft('A.SoH');
    writeFileSync(at('B.SoH'), 'another');
    const s = session();
    await call(s, 'open_design', { path: 'A.SoH' });
    expect(await refusal(call(s, 'save_design', { path: 'B.SoH' }) as Promise<unknown>)).toMatch(/B\.SoH already exists.*replace_changed: true/);
    expect(readFileSync(at('B.SoH'), 'utf8')).toBe('another');
    await call(s, 'save_design', { path: 'B.SoH', replace_changed: true });
    expect(s.path).toBe(at('B.SoH'));
  });

  it('copy: true leaves the design with its file and its unsaved changes', async () => {
    spacecraft('A.SoH');
    const s = session();
    await call(s, 'open_design', { path: 'A.SoH' });
    rename(s, 'Two');
    const r = await call(s, 'save_design', { path: 'Stop 1.SoH', copy: true });
    expect(r.text).toContain(`still has its own file, ${at('A.SoH')}`);
    expect([s.path, s.unsaved]).toEqual([at('A.SoH'), true]);
    expect(loadDesign(new Uint8Array(readFileSync(at('Stop 1.SoH')))).name).toBe('Two');
    await call(s, 'save_design', { path: 'Stop 1.SoH', copy: true });
    await call(s, 'save_design', { path: 'A.SoH', copy: true });
    expect(s.unsaved).toBe(false);
    expect(await refusal(call(s, 'save_design', { copy: true }) as Promise<unknown>)).toMatch(/copy needs a path/);
  });
});
