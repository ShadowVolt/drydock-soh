// SPDX-License-Identifier: MIT
// The companion in the session: save_design writes it inside the design's own file; open_design reads the file beside an
// older design, <design>.drydock.json, which the save then renames (never one that was read as unreadable), and a design
// allowed from outside the project folder brings that file with it.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { addRoom, applyEdits, EMPTY_COMPANION, newDesign, PART_TYPES, readCompanion, saveDesign, writeCompanion } from '@drydock-soh/core/api';
import * as api from '@drydock-soh/core/api';
import { fileURLToPath } from 'node:url';
import { describeChange, OpenedAnother, Session } from '../src/session';
import { HandEdits } from '../src/hand-edits';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import type { ToolDef } from '../src/tool';
import { CompanionCopies, NOTES_UNREAD, splitSoh, withCompanion } from '../src/companion-inside';
import { textInside } from './helpers/inside';

let base: string;
let root: string;
let outside: string;

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-companion-'));
  root = join(base, 'project');
  outside = join(base, 'elsewhere');
  mkdirSync(root);
  mkdirSync(outside);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const find = (name: string): ToolDef => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => find(name).handler(s, input);
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** A spacecraft with one room, saved as `file`; the id of its room void. */
function withRoom(file: string): number {
  const d = applyEdits(newDesign('spacecraft', 'Tender'), [addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
  writeFileSync(file, saveDesign(d));
  return d.parts.find((p) => p.type === PART_TYPES.RoomVoid)!.id;
}

/**
 * A companion as someone might have written it by hand: on one line, with a part's name, a top-level key this version
 * doesn't know, and a name under a key that isn't a part id (kept raw as unused).
 */
const handWritten = (vid: number): string =>
  `{"drydock":1,"notes":{"by":"hand"},"names":{"${vid}":"Main hold","bridge":"x"},"stationSets":{},"probes":[]}`;

describe('the companion file in the session', () => {
  it('open reads the companion beside the design, save puts it inside the design unchanged and renames the file', async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    const text = handWritten(vid);
    writeFileSync(join(root, 'Tender.drydock.json'), text);
    const s = new Session(rootedFiles(root));
    const opened = await call(s, 'open_design', { path: 'Tender.SoH' });
    // The name under "bridge" is left out of use with a warning that names the file; it is kept raw for the write.
    expect(opened.warnings).toHaveLength(1);
    expect(opened.warnings![0]).toMatch(/^Tender\.drydock\.json: .*bridge/);
    expect(opened.text).toMatch(/came from the \.drydock\.json file beside it/);
    expect(s.companionPath).toBe(join(root, 'Tender.drydock.json'));
    expect(s.companionUnreadable).toBe(false);
    expect(s.doc!.companion.names).toEqual({ [vid]: 'Main hold' });
    expect(s.unsaved).toBe(false);
    await call(s, 'save_design', {});
    const read = readCompanion(text);
    expect(textInside(join(root, 'Tender.SoH'))).toBe(writeCompanion(read.companion));
    expect(existsSync(join(root, 'Tender.drydock.json'))).toBe(false);
    expect(readFileSync(join(root, 'Tender.drydock.json.old'), 'utf8')).toBe(text);
    // The raw entries came through: the unknown key and the name under a key that isn't a part id.
    expect(textInside(join(root, 'Tender.SoH'))).toMatch(/"notes"[\s\S]*"bridge"|"bridge"[\s\S]*"notes"/);
  });

  it('a design with no companion file opens with no warning, and saving it unchanged makes no companion file', async () => {
    withRoom(join(root, 'Tender.SoH'));
    const s = new Session(rootedFiles(root));
    const opened = await call(s, 'open_design', { path: 'Tender.SoH' });
    expect(opened.warnings ?? []).toEqual([]);
    await call(s, 'save_design', {});
    expect(existsSync(join(root, 'Tender.drydock.json'))).toBe(false);
  });

  it('an unreadable companion: the design opens with a warning naming the file, and save leaves the file as it was', async () => {
    withRoom(join(root, 'Tender.SoH'));
    const broken = '{"drydock": 1, "names": ';
    writeFileSync(join(root, 'Tender.drydock.json'), broken);
    const s = new Session(rootedFiles(root));
    const opened = await call(s, 'open_design', { path: 'Tender.SoH' });
    expect(opened.warnings).toHaveLength(1);
    expect(opened.warnings![0]).toMatch(/^Tender\.drydock\.json: /);
    expect(s.companionUnreadable).toBe(true);
    const saved = await call(s, 'save_design', {});
    expect(readFileSync(join(root, 'Tender.drydock.json'), 'utf8')).toBe(broken);
    expect(saved.text).toMatch(/Tender\.drydock\.json/);
    expect(saved.text).toMatch(/left as it was/);
    // Saved under another name, the broken file still isn't copied or written over, and no empty one appears.
    const again = await call(s, 'save_design', { path: 'Copy.SoH' });
    expect(existsSync(join(root, 'Copy.drydock.json'))).toBe(false);
    expect(again.text).toMatch(/Tender\.drydock\.json/);
    expect(readFileSync(join(root, 'Tender.drydock.json'), 'utf8')).toBe(broken);
  });

  it('a companion edit is refused while the companion file is unreadable, since it could never be saved', async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    writeFileSync(join(root, 'Tender.drydock.json'), 'not json');
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    expect(await refusal(call(s, 'name_part', { id: vid, name: 'Main' }))).toMatch(/Tender\.drydock\.json/);
    expect(s.doc!.undoLabel).toBeNull();
  });

  it('a design allowed from outside the root brings its companion with it, and nothing else', async () => {
    const vid = withRoom(join(outside, 'Far.SoH'));
    writeFileSync(join(outside, 'Far.drydock.json'), handWritten(vid));
    writeFileSync(join(outside, 'Other.drydock.json'), '{}');
    const files = rootedFiles(root);
    files.allow(join(outside, 'Far.SoH'));
    const s = new Session(files);
    await call(s, 'open_design', { path: join(outside, 'Far.SoH') });
    expect(s.doc!.companion.names).toEqual({ [vid]: 'Main hold' });
    // The companion can be read and written; its neighbours stay closed.
    await files.read(join(outside, 'Far.drydock.json'));
    await files.write(join(outside, 'Far.drydock.json'), new TextEncoder().encode(readFileSync(join(outside, 'Far.drydock.json'), 'utf8')));
    for (const p of ['Other.drydock.json', 'Far.SoH.drydock.json', 'Far.json']) {
      expect(await refusal(files.read(join(outside, p)))).toMatch(/outside the project folder/);
    }
  });

  it('a folder where an older companion file would be stops no save: the names are inside the design', async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    await call(s, 'name_part', { id: vid, name: 'Main' });
    mkdirSync(join(root, 'Tender.drydock.json'));
    await call(s, 'save_design', {});
    expect(s.unsaved).toBe(false);
    expect(readCompanion(textInside(join(root, 'Tender.SoH'))!).companion.names).toEqual({ [vid]: 'Main' });
  });

  it('Save As onto a design with a companion file renames that file and puts an empty companion inside when ours is empty, and says so', async () => {
    withRoom(join(root, 'Tender.SoH'));
    const vid = withRoom(join(root, 'Other.SoH'));
    // The old Other's companion: applied by part id, it would name our void.
    writeFileSync(join(root, 'Other.drydock.json'), handWritten(vid));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    const saved = await call(s, 'save_design', { path: 'Other.SoH' });
    expect(textInside(join(root, 'Other.SoH'))).toBe(writeCompanion(EMPTY_COMPANION));
    expect(existsSync(join(root, 'Other.drydock.json'))).toBe(false);
    expect(saved.text).toMatch(/it is now .*Other\.drydock\.json\.old/);
    await call(s, 'open_design', { path: 'Other.SoH' });
    expect(s.doc!.companion.names).toEqual({});
  });

  it('Save As with our own companion onto a design with a companion file says the old one was renamed', async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    withRoom(join(root, 'Other.SoH'));
    writeFileSync(join(root, 'Other.drydock.json'), handWritten(vid));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    await call(s, 'name_part', { id: vid, name: 'Ours' });
    const saved = await call(s, 'save_design', { path: 'Other.SoH' });
    expect(readCompanion(textInside(join(root, 'Other.SoH'))!).companion.names).toEqual({ [vid]: 'Ours' });
    expect(saved.text).toMatch(/companion file of another design was beside it/);
    // Saving again to the same place finds none.
    await call(s, 'name_part', { id: vid, name: 'Ours again' });
    expect((await call(s, 'save_design', {})).text).not.toMatch(/companion file/);
  });

  it('an unreadable companion, saved under another name that has a companion file: that file is renamed, and nothing goes inside', async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    const broken = 'not json';
    writeFileSync(join(root, 'Tender.drydock.json'), broken);
    withRoom(join(root, 'Copy.SoH'));
    writeFileSync(join(root, 'Copy.drydock.json'), handWritten(vid));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    const saved = await call(s, 'save_design', { path: 'Copy.SoH' });
    expect(textInside(join(root, 'Copy.SoH'))).toBeNull();
    expect(existsSync(join(root, 'Copy.drydock.json'))).toBe(false);
    expect(saved.text).toMatch(/companion file of another design was beside it/);
    expect(readFileSync(join(root, 'Tender.drydock.json'), 'utf8')).toBe(broken);
    // Saved back over its own file, the unreadable companion is still left as it was.
    await call(s, 'save_design', { path: 'Tender.SoH' });
    expect(readFileSync(join(root, 'Tender.drydock.json'), 'utf8')).toBe(broken);
  });

  it('an unreadable companion the user fixes before saving over its own path: the fixed file is left as it is, said once', async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    writeFileSync(join(root, 'Tender.drydock.json'), 'not json');
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    // The user follows the open warning and fixes the file, then saves the design's edits.
    const fixed = handWritten(vid);
    writeFileSync(join(root, 'Tender.drydock.json'), fixed);
    for (const path of [undefined, join('.', 'Tender.SoH'), join(root, 'Tender.SoH'), ...(process.platform === 'win32' ? ['tender.soh'] : [])]) {
      const saved = await call(s, 'save_design', path === undefined ? {} : { path });
      expect(readFileSync(join(root, 'Tender.drydock.json'), 'utf8')).toBe(fixed);
      expect(saved.text).not.toMatch(/replaced|empty companion/);
      expect(saved.text.match(/couldn't be read/g)).toHaveLength(1);
      expect(saved.text).toMatch(/Tender\.drydock\.json couldn't be read when the design was opened, so it was left as it was/i);
    }
  });

  for (const [what, there] of [
    ["can't be read", 'not json'],
    ['is from a newer Drydock', '{"drydock":99,"names":{"1":"Main hold"},"stationSets":{},"probes":[]}'],
  ] as const) {
    it(`Save As onto a design whose companion file ${what}: that file is renamed and the result says so`, async () => {
      const vid = withRoom(join(root, 'Tender.SoH'));
      withRoom(join(root, 'Other.SoH'));
      writeFileSync(join(root, 'Other.drydock.json'), there);
      const s = new Session(rootedFiles(root));
      await call(s, 'open_design', { path: 'Tender.SoH' });
      const saved = await call(s, 'save_design', { path: 'Other.SoH', replace_changed: true });
      expect(textInside(join(root, 'Other.SoH'))).toBe(writeCompanion(EMPTY_COMPANION));
      expect(saved.text).toMatch(/it is now .*Other\.drydock\.json\.old/);
      // With a companion of our own, ours goes inside, and the old file is still said to be renamed.
      writeFileSync(join(root, 'Third.SoH'), readFileSync(join(root, 'Tender.SoH')));
      writeFileSync(join(root, 'Third.drydock.json'), there);
      await call(s, 'name_part', { id: vid, name: 'Ours' });
      const ours = await call(s, 'save_design', { path: 'Third.SoH', replace_changed: true });
      expect(readCompanion(textInside(join(root, 'Third.SoH'))!).companion.names).toEqual({ [vid]: 'Ours' });
      expect(ours.text).toMatch(/it is now .*Third\.drydock\.json\.old/);
    });
  }

  it('Save As of an unreadable companion onto a design with an unreadable one: that one is renamed, ours is left as it was', async () => {
    withRoom(join(root, 'Tender.SoH'));
    writeFileSync(join(root, 'Tender.drydock.json'), 'not json');
    withRoom(join(root, 'Other.SoH'));
    writeFileSync(join(root, 'Other.drydock.json'), '{"drydock":99}');
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    const saved = await call(s, 'save_design', { path: 'Other.SoH', replace_changed: true });
    expect(textInside(join(root, 'Other.SoH'))).toBeNull();
    expect(readFileSync(join(root, 'Tender.drydock.json'), 'utf8')).toBe('not json');
    expect(saved.text).toMatch(/companion file of another design was beside it/);
    expect(saved.text).toMatch(/Tender\.drydock\.json couldn't be read when the design was opened/);
  });

  it("a recovery copy whose notes couldn't be read, saved over its ship, leaves the ship's notes: inside it, or in the file beside it", async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    const ship = saveDesign(applyEdits(newDesign('spacecraft', 'Tender'), []).design);
    // A newer Drydock's.
    const newer = withCompanion(ship, handWritten(vid));
    newer[ship.length + 11] = 9;
    writeFileSync(join(root, 'Tender.SoH'), newer);
    writeFileSync(join(root, 'Tender.recovery.SoH'), withCompanion(ship, NOTES_UNREAD, true));
    const s = new Session(rootedFiles(root));
    // No file beside the copy is named: there is none.
    expect((await call(s, 'open_design', { path: 'Tender.recovery.SoH' })).text).not.toMatch(/recovery\.drydock\.json/);
    const saved = await call(s, 'save_design', { path: 'Tender.SoH', replace_changed: true });
    expect(splitSoh(new Uint8Array(readFileSync(join(root, 'Tender.SoH')))).block).toEqual(splitSoh(newer).block);
    expect(saved.text).toContain(`the ones in ${join(root, 'Tender.SoH')} were left as they are`);
    writeFileSync(join(root, 'Old.SoH'), ship);
    writeFileSync(join(root, 'Old.drydock.json'), 'not json');
    await call(s, 'open_design', { path: 'Tender.recovery.SoH' });
    const beside = await call(s, 'save_design', { path: 'Old.SoH', replace_changed: true });
    expect(readFileSync(join(root, 'Old.drydock.json'), 'utf8')).toBe('not json');
    expect(beside.text).toMatch(/Old\.drydock\.json was left as it was/);
  });

  it("a save over damaged notes keeps them on this PC first, and a ship only opened has its notes there", async () => {
    const vid = withRoom(join(root, 'Tender.SoH'));
    const ship = new Uint8Array(readFileSync(join(root, 'Tender.SoH')));
    const good = withCompanion(ship, handWritten(vid));
    writeFileSync(join(root, 'Tender.SoH'), good);
    const s = new Session(rootedFiles(root));
    s.projectRoot = root;
    s.copies = new CompanionCopies(join(base, 'copies'));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    expect((await s.copies.find(join(root, 'Tender.SoH')))?.text).toBe(handWritten(vid));
    const bad = good.slice();
    bad[bad.length - 1]! ^= 1;
    writeFileSync(join(root, 'Tender.SoH'), bad);
    await call(s, 'open_design', { path: 'Tender.SoH' });
    const saved = await call(s, 'save_design', {});
    const kept = readdirSync(join(base, 'copies')).filter((n) => n.endsWith('.block'));
    expect(kept).toHaveLength(1);
    expect(new Uint8Array(readFileSync(join(base, 'copies', kept[0]!)))).toEqual(bad.slice(ship.length));
    expect(saved.text).toContain(kept[0]);
  });

  it('no companion anywhere: saving, and saving under another name, makes none', async () => {
    withRoom(join(root, 'Tender.SoH'));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Tender.SoH' });
    const saved = await call(s, 'save_design', { path: 'Copy.SoH' });
    await call(s, 'save_design', {});
    expect(readdirSync(root).filter((n) => n.endsWith('.json'))).toEqual([]);
    // Without the test folder's own name, which is in the full path it gives.
    expect(saved.text.replaceAll(root, '')).not.toMatch(/companion|\.drydock\.json/);
  });

  it('a companion that is a link is not read or written through: open reports it, save leaves its target alone', async () => {
    const vid = withRoom(join(outside, 'Far.SoH'));
    const far = mkdtempSync(join(base, 'far-'));
    writeFileSync(join(far, 'target.json'), handWritten(vid));
    // A link to a file where the system allows one (Windows needs a privilege for it), else a junction to a folder.
    try {
      symlinkSync(join(far, 'target.json'), join(outside, 'Far.drydock.json'), 'file');
    } catch {
      symlinkSync(far, join(outside, 'Far.drydock.json'), 'junction');
    }
    const files = rootedFiles(root);
    files.allow(join(outside, 'Far.SoH'));
    const s = new Session(files);
    const r = await call(s, 'open_design', { path: join(outside, 'Far.SoH') });
    const warned = (r.warnings ?? []).join(' ');
    expect(warned).toMatch(/Far\.drydock\.json/);
    expect(warned).toMatch(/leads to/);
    expect(s.doc!.companion.names).toEqual({});
    expect(s.companionUnreadable).toBeTruthy();
    await call(s, 'save_design', {});
    expect(readFileSync(join(far, 'target.json'), 'utf8')).toBe(handWritten(vid));
    expect(readdirSync(far)).toEqual(['target.json']);
  });
});

// ------------------------------------------------------------------ a session on a shared document

/** The app's sample design: Hull #1, a 20 x 40 x 10 ft box, and Mesh #2 "Fin", a 2 x 4 x 4 ft box beside it. */
function sampleBytes(): Uint8Array {
  const { design } = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
    api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }, undefined, { group: 'Fin' }),
  ]);
  return api.saveDesign(design);
}
const sample = sampleBytes();
const move1 = api.transformParts([1], api.translation([1, 0, 0]));
type Doc = ReturnType<typeof api.DesignDocument.load>;
type Cmd = Parameters<Doc['apply']>[0];
const moveCmd = (ids: number[]): Cmd => api.commandOfEdits([api.transformParts(ids, api.translation([1, 0, 0]))], 'Move');
function rec(h: HandEdits, doc: Doc, ops: readonly string[], cmd: Cmd): void {
  const before = doc.design;
  const change = doc.apply(cmd);
  h.edit(ops, change, before, doc.design);
}
function deferred<T>(): { promise: Promise<T>; resolve: (v: T) => void } {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}
const toolDir = fileURLToPath(new URL('../src/tools/', import.meta.url));
const toolFiles = (): string[] => readdirSync(toolDir).filter((f) => f.endsWith('.ts')).map((f) => join(toolDir, f));
/** The names `file` imports from `spec`, in `import { a, type b as c } from 'spec'` and `import * as x from 'spec'` forms. */
function importedNames(file: string, spec: string): string[] {
  const text = readFileSync(file, 'utf8');
  const quoted = spec.replace(/[/\\^$*+?.()|[\]{}-]/g, '\\$&');
  const names: string[] = [];
  for (const m of text.matchAll(new RegExp(`import\\s+(?:type\\s+)?\\{([^}]*)\\}\\s*from\\s*['"]${quoted}['"]`, 'g'))) {
    for (const n of m[1]!.split(',')) {
      const name = n.trim().replace(/^type\s+/, '').split(/\s+as\s+/)[0]!.trim();
      if (name) names.push(name);
    }
  }
  if (new RegExp(`import\\s+\\*\\s+as\\s+\\w+\\s+from\\s*['"]${quoted}['"]`).test(text)) names.push('*');
  return names;
}

describe('a session on a shared document', () => {
  let doc: Doc;
  let s: Session;
  let files: ReturnType<typeof rootedFiles>;
  beforeEach(() => {
    files = rootedFiles(root);
    doc = api.DesignDocument.load(sample);
    s = new Session(files);
    s.attach(doc, null, { companionUnreadable: false });
    s.setBaseline(doc.design, api.allChecks(doc.design).problems);
  });

  it('attach uses the document it is given, and the delta is against the baseline the host set', async () => {
    const doc = api.DesignDocument.load(sample); const s = new Session(files);
    s.attach(doc, null, { companionUnreadable: false }); expect(s.doc).toBe(doc); expect(s.unsaved).toBe(false);
    const base = api.allChecks(doc.design).problems; s.setBaseline(doc.design, base);
    expect((await s.edit('Move', [api.transformParts([1], api.translation([1, 0, 0]))])).delta!.unchanged).toBe(base.length);
  });

  it('with a checker the session runs no check of its own, and the edit is applied before the check answers', async () => {
    const held = deferred<api.CheckResult>(); let asked = 0; s.checker = () => (asked++, held.promise);
    const p = s.edit('Move', [move1]); expect(doc.undoLabel).toBe('Move'); expect(asked).toBe(1);
    held.resolve(api.allChecks(doc.design)); expect((await p).delta).toBeDefined();
  });

  it('a check that fails leaves the edit made and says so', async () => {
    const base = s.lastProblems;
    s.checker = () => Promise.reject(new Error('the check worker stopped'));
    const r = await s.edit('Move', [move1]);
    expect(r.text.endsWith("The check didn't finish (the check worker stopped), so what it found isn't known. Call check to try again.")).toBe(true);
    expect(r.text).toBe("Move: 1 part changed.\nThe check didn't finish (the check worker stopped), so what it found isn't known. Call check to try again.");
    expect(doc.undoLabel).toBe('Move'); expect(r.delta).toBeUndefined();
    expect(s.lastProblems).toBe(base);
  });

  it('no tool runs a check except through the session', () => {
    expect(toolFiles().length).toBeGreaterThan(5);
    expect(importedNames(join(toolDir, 'see.ts'), '@drydock-soh/core/api')).toContain('VIEW_NAMES');
    // the import specifiers of every file under src/tools: none imports allChecks or checkDesign from the core api (prose in a description may name them)
    for (const f of toolFiles()) expect(importedNames(f, '@drydock-soh/core/api')).not.toEqual(expect.arrayContaining(['allChecks']));
    for (const f of toolFiles()) expect(importedNames(f, '@drydock-soh/core/api')).not.toEqual(expect.arrayContaining(['checkDesign']));
    for (const f of toolFiles()) expect(importedNames(f, '@drydock-soh/core/api')).not.toContain('*');
  });

  it("name_part answers in one line, gives the companion api.setPartName gives in one undo step, and save_design writes it", async () => {
    const r = await call(s, 'name_part', { id: 2, name: '  Fin  ' });
    expect(r.text).toBe('Rename Part: the part names changed.');
    const twin = api.DesignDocument.load(sample);
    twin.apply(api.commandOfCompanionEdit(api.setPartName(2, 'Fin')));
    expect(doc.companion).toEqual(twin.companion);
    expect(doc.companion.names).toEqual({ 2: 'Fin' });
    expect(doc.design.parts.find((p) => p.id === 2)!.header.group).toBe('Fin');
    expect(doc.undoLabel).toBe('Rename Part');
    expect((await call(s, 'name_part', { id: 2 })).text).toBe('Clear Part Name: the part names changed.');
    expect(doc.companion.names).toEqual({});
    doc.undo();
    expect(doc.companion.names).toEqual({ 2: 'Fin' });
    expect(await refusal(call(s, 'name_part', { id: 2, name: 'x'.repeat(65) }))).toMatch(/^name_part: .*64/);
    expect(await refusal(call(s, 'name_part', { id: 999, name: 'Gone' }))).toMatch(/no part 999/);
    await call(s, 'save_design', { path: 'Named.SoH' });
    expect(readCompanion(textInside(join(root, 'Named.SoH'))!).companion.names).toEqual({ 2: 'Fin' });
  });

  it('attach with an unreadable companion refuses companion edits', async () => {
    s.attach(doc, null, { companionUnreadable: true });
    await expect(s.companionEdit(api.setPartName(1, 'Main'))).rejects.toThrow(/couldn't be read/);   // setPartName returns a CompanionEdit
  });

  it('a reference or symmetry change is said in the companion words, and the refusal names them while the file is unreadable', async () => {
    const plane = { id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 0, 0], u: [0, -1, 0], v: [0, 0, 1], widthFt: 10, heightFt: 5, opacity: 0.5, locked: false, shown: true } as const;
    expect((await s.companionEdit(api.setReference(plane))).text).toMatch(/the reference pictures changed/);
    expect((await s.companionEdit(api.setLiveSymmetry(1, { axis: 'x', at: 0, keep: 'positive' }))).text).toMatch(/the live symmetry changed/);
    expect(describeChange({ kind: 'companion', keys: ['references', 'symmetry'] })).toBe('the reference pictures changed, the live symmetry changed');
    s.attach(doc, null, { companionUnreadable: true });
    await expect(s.companionEdit(api.setLiveSymmetry(1, null))).rejects.toThrow(/reference pictures and live symmetry can't be changed/);
  });

  it("Claude's whole-part move takes the part's live symmetry plane with it, in the same undo step", async () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    await s.companionEdit(api.setLiveSymmetry(1, sym));
    const r = await call(s, 'transform_parts', { ids: [1], matrix: api.translation([6, 0, 0]) });
    expect(JSON.stringify(r)).toMatch(/the live symmetry changed/);
    expect(doc.companion.symmetry['1']).toEqual({ ...sym, at: 6 });
    doc.undo();
    expect(doc.companion.symmetry['1']).toEqual(sym);
  });

  it("Claude's apply_edits that moves a live part whole and edits it in place is refused, with no undo step", async () => {
    await s.companionEdit(api.setLiveSymmetry(1, { axis: 'x', at: 0, keep: 'positive' }));
    const design = doc.design;
    const steps = doc.undoLabel;
    const edits = [api.transformParts([1], api.translation([6, 0, 0])), api.moveElements(1, { points: [[0, 0, 0]] }, api.translation([0, 0, 1]))];
    expect(await refusal(call(s, 'apply_edits', { label: 'move and pull', edits }))).toMatch(/part 1 has live symmetry on, and its plane moves with the part\. Send the move in its own call\./);
    expect(doc.design).toBe(design);
    expect(doc.undoLabel).toBe(steps);
  });

  it("Claude's run_script that moves a live part whole and edits it in place is refused, with no undo step", async () => {
    await s.companionEdit(api.setLiveSymmetry(1, { axis: 'x', at: 0, keep: 'positive' }));
    const design = doc.design;
    const steps = doc.undoLabel;
    const code = 'api.transformParts([1], api.translation([6, 0, 0])); api.moveElements(1, { points: [[-4, 20, -5]] }, api.translation([0, 0, 1]));';
    expect(await refusal(call(s, 'run_script', { code, description: 'move and pull' }))).toMatch(/part 1 has live symmetry on, and its plane moves with the part\. Send the move in its own call\./);
    expect(doc.design).toBe(design);
    expect(doc.undoLabel).toBe(steps);
  });

  it("a turn that leaves a live part's plane at a slant tells Claude once that its symmetry is off", async () => {
    await s.companionEdit(api.setLiveSymmetry(1, { axis: 'x', at: 0, keep: 'positive' }));
    const r = (await call(s, 'transform_parts', { ids: [1], matrix: api.rotation([0, 0, 1], 30) })) as { text: string; warnings?: string[] };
    const said = [r.text, ...(r.warnings ?? [])].join(' ');
    expect(said.match(/live symmetry was turned off/g)).toHaveLength(1);
    expect(doc.companion.symmetry['1']).toBeUndefined();
  });

  it("Claude's duplicate_linked and push_pull give the design the hand gives, both copies changed, and unlink_part ends the link", async () => {
    const m = api.translation([0, 60, 0]);
    const pull = { id: 1, region: { faces: [0] }, opts: { distance: 1 } } as const;
    await call(s, 'duplicate_linked', { id: 1, matrix: m });
    const r = await call(s, 'push_pull', pull);
    expect(r.warnings).toContain('linked copy 3 of part 1 changed with it');
    // The hand: the page's own wrapping (api.handEdits) on a fresh copy of the design.
    const hand = api.DesignDocument.load(sample);
    hand.apply(api.commandOf(api.duplicateLinked(1, m)));
    hand.apply(api.commandOfEdits(api.handEdits([api.pushPull(pull.id, pull.region, pull.opts)], hand.companion), 'Push-pull'));
    expect(api.saveDesign(doc.design)).toEqual(api.saveDesign(hand.design));
    expect(doc.companion.links).toEqual(hand.companion.links);
    expect(api.getPart(doc.design, 3)!.faces).not.toEqual(api.getPart(api.loadDesign(sample), 1)!.faces);
    expect((await call(s, 'unlink_part', { part: 3 })).text).toMatch(/the linked copies changed/);
    expect(doc.companion.links).toEqual({});
  });

  it('takeHandNote gives the note once', () => {
    s.attach(doc, null, { companionUnreadable: false }); rec(s.hand, doc, ['transformParts'], moveCmd([1]));
    expect(s.takeHandNote()).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./); expect(s.takeHandNote()).toBeNull();
  });

  it('the first attach to a session opens no other design', () => {
    const fresh = new Session(files);
    const d = api.DesignDocument.load(sample);
    fresh.attach(d, 'ships/Sample.SoH', { companionUnreadable: false });
    rec(fresh.hand, d, ['transformParts'], moveCmd([1]));
    expect(fresh.takeHandNote()).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./);
  });

  it('a design swapped before any call was answered on it opens no other design (the app'+"'"+'s start-up placeholder)', () => {
    const fresh = new Session(files);
    const placeholder = api.DesignDocument.load(sample);
    fresh.attach(placeholder, null, { companionUnreadable: false });
    fresh.attach(api.DesignDocument.load(sample), 'ships/Start.SoH', { companionUnreadable: false });
    expect(fresh.takeHandNote()).toBeNull();
    // A real swap after that call still names the new design.
    fresh.attach(api.DesignDocument.load(sample), 'ships/Later.SoH', { companionUnreadable: false });
    expect(fresh.takeHandNote()).toMatch(/^The user opened another design in this window: Later.SoH./);
  });

  it('the opened line keeps a long file name to one short line', () => {
    s.takeHandNote(); // Claude has had a call on the design before the swap
    s.attach(api.DesignDocument.load(sample), `ships/${'A'.repeat(120)}.SoH`, { companionUnreadable: false });
    const note = s.takeHandNote()!;
    const name = /^The user opened another design in this window: (.*)\. Work from that design/.exec(note)![1]!;
    expect(name.length).toBeLessThanOrEqual(80);
    expect(name.endsWith('...')).toBe(true);
  });

  it('after an attach the first note says another design was opened, then the hand edits', () => {
    s.takeHandNote(); // Claude has had a call on the design before the swap
    const other = api.DesignDocument.load(sample);
    other.apply(api.commandOfEdits([api.setDesignProperties({ name: 'Cutter' })], 'Rename'));
    s.attach(other, null, { companionUnreadable: false });
    rec(s.hand, other, ['transformParts'], moveCmd([1]));
    expect(s.takeHandNote()).toBe(
      'The user opened another design in this window: Cutter. Work from that design; nothing from the one before it carries over.\n' +
        "Since your last call the user changed the design by hand: moved part 1. These are the user's own changes; build on them.",
    );
    expect(s.takeHandNote()).toBeNull();
    s.attach(api.DesignDocument.load(sample), 'ships/Tender.SoH', { companionUnreadable: false });
    expect(s.takeHandNote()).toBe('The user opened another design in this window: Tender.SoH. Work from that design; nothing from the one before it carries over.');
    // Attaching the open document again opens no other design.
    s.attach(s.doc!, 'ships/Renamed.SoH', { companionUnreadable: false });
    expect(s.takeHandNote()).toBeNull();
  });

  it('a call pinned to its document is refused once the user opens another, and neither design changes', async () => {
    const other = api.DesignDocument.load(sample);
    other.apply(api.commandOfEdits([api.setDesignProperties({ name: 'Cutter' })], 'Rename'));
    s.callDoc = doc; s.attach(other, null, { companionUnreadable: false });
    const mine = doc.design; const theirs = other.design;
    const r = s.edit('Move', [move1]);
    await expect(r).rejects.toBeInstanceOf(OpenedAnother);
    await expect(r).rejects.toThrow('The user opened another design in this window, so nothing was done. Call get_design_summary to see it. The design open now is Cutter.');
    expect(doc.design).toBe(mine); expect(other.design).toBe(theirs); expect(other.undoLabel).toBe('Rename');
    s.callDoc = other; expect((await s.edit('Move', [move1])).text).toMatch(/^Move: 1 part changed/);
  });

  it('after its own change a pinned call reads the design it changed, even once another is open', async () => {
    const held = deferred<api.CheckResult>(); s.checker = () => held.promise;
    s.callDoc = doc; s.callChanged = false;
    const p = s.edit('Move', [move1]); expect(s.callChanged).toBe(true);
    s.attach(api.DesignDocument.load(sample), null, { companionUnreadable: false });
    held.resolve(api.allChecks(doc.design)); await p;
    expect(s.requireDoc('read')).toBe(doc);
  });

  it('a write that waits while the user opens another design applies nothing', async () => {
    const other = api.DesignDocument.load(sample);
    s.callDoc = doc; const mine = doc.design;
    await expect(s.editThenWrite('Move', [move1], async () => s.attach(other, 'ships/Other.SoH', { companionUnreadable: false }))).rejects.toThrow(/The design open now is Other\.SoH\./);
    expect(doc.design).toBe(mine); expect(doc.undoLabel).toBeNull(); expect(other.undoLabel).toBeNull();
  });

  it('takeHandNote without the opened line leaves it out and clears it, and keeps the hand edits', () => {
    const other = api.DesignDocument.load(sample);
    s.attach(other, 'ships/Tender.SoH', { companionUnreadable: false });
    rec(s.hand, other, ['transformParts'], moveCmd([1]));
    const note = s.takeHandNote({ withoutOpened: true })!;
    expect(note).not.toContain('The user opened another design'); expect(note).toMatch(/^Since your last call the user changed the design by hand: moved part 1\./);
    expect(s.takeHandNote()).toBeNull();
  });

  it('markSeen sets what Claude saw: a hand edit while the call waited reaches the next note', async () => {
    const held = deferred<api.CheckResult>(); s.checker = () => held.promise;
    expect(s.takeHandNote()).toBeNull();   // beforeEach's attach was the first: no other design was open
    const p = s.edit('Move', [move1]);
    const claudeSaw = doc.design;
    rec(s.hand, doc, ['transformParts'], api.commandOfEdits([api.transformParts([2], api.translation([0, 1, 0]))], 'Move'));
    held.resolve(api.allChecks(doc.design)); await p;
    s.markSeen(claudeSaw);
    expect(s.takeHandNote()).toMatch(/by hand: moved part 2\./);
  });

  it('checkNow goes through the checker when there is one, and runs allChecks here when not', async () => {
    s.checker = null;
    expect((await s.checkNow()).problems).toEqual(api.allChecks(doc.design).problems);
    const seen: unknown[] = [];
    s.checker = async (o) => (seen.push(o), api.allChecks(doc.design, o));
    await s.checkNow({ shapeNotes: true });
    expect(seen).toEqual([{ shapeNotes: true }]);
  });
});
