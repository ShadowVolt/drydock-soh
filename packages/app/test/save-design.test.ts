// SPDX-License-Identifier: MIT
// Saving to a path, over real files: which files are the design's own, what is asked about any other, and a saved copy.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { asClaudes } from '../src/main/claude-open';
import { ClaudeSaves } from '../src/renderer/claude-save';
import { TEXT } from '../src/shared/text';
import * as api from '@drydock-soh/core/api';
import { settle } from './helpers/loop-host';
import { realMain, type RealMain, type Tab } from './helpers/real-main';
import { sampleBytes } from './helpers/sample';

let base: string, dir: string, main: RealMain, t: Tab;
const at = (f: string): string => join(dir, f);
const move = (t: Tab): Promise<unknown> => t.s.host.edit('Move', [api.transformParts([1], api.translation([1, 0, 0]))]);

beforeEach(async () => {
  base = mkdtempSync(join(tmpdir(), 'drydock-save-design-'));
  dir = join(base, 'project');
  main = realMain(dir, join(base, 'settings'));
  writeFileSync(at('Ship.SoH'), sampleBytes());
  t = await main.tab(at('Ship.SoH'));
  await settle();
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

describe('the design\'s own files', () => {
  it('a save back over the first file after a numbered copy asks nothing', async () => {
    await move(t);
    expect(await t.s.saveTo(at('Ship 2.SoH'))).toBe(true);
    await move(t);
    expect(await t.s.saveTo(at('Ship.SoH'))).toBe(true);
    expect(t.bridge.questions).toEqual([]);
    expect(t.s.path).toBe(at('Ship.SoH'));
    await move(t);
    expect(await t.s.saveTo(at('Ship 2.SoH'))).toBe(true);
    expect(t.bridge.questions).toEqual([]);
  });
});

describe("a file that isn't the design's own", () => {
  const other = new TextEncoder().encode('somebody else');
  const T = TEXT.claude;

  it('is asked about as Claude, by its name, and a no is told as one', async () => {
    writeFileSync(at('Other.SoH'), other);
    const r = await new ClaudeSaves(t.s).save({ kind: 'save', path: at('Other.SoH') });
    const q = t.bridge.questions[0]!;
    expect(q).toEqual({ title: T.asks, message: T.wantsReplace('Other.SoH'), detail: T.replaceOther('Ship'), buttons: [T.replace, T.dontReplace], cancelId: 1, defaultId: 1 });
    expect(r).toEqual({ ok: false, text: T.notReplaced(at('Other.SoH')) });
    expect(new Uint8Array(readFileSync(at('Other.SoH')))).toEqual(other);
    expect(t.s.path).toBe(at('Ship.SoH'));
  });

  it('is replaced on a yes', async () => {
    writeFileSync(at('Other.SoH'), other);
    t.bridge.answers.push(0);
    expect((await new ClaudeSaves(t.s).save({ kind: 'save', path: at('Other.SoH') })).text).toContain(T.saved(at('Other.SoH')));
    expect(t.s.path).toBe(at('Other.SoH'));
  });

  it("an earlier file of the design's that another program changed is asked about too, for that reason", async () => {
    expect(await t.s.saveTo(at('Ship 2.SoH'))).toBe(true);
    writeFileSync(at('Ship.SoH'), other);
    await new ClaudeSaves(t.s).save({ kind: 'save', path: at('Ship.SoH') });
    expect(t.bridge.questions[0]!.detail).toBe(T.replaceChanged('Ship 2'));
  });

  it('files of a design opened before are not this one\'s', async () => {
    expect(await t.s.saveTo(at('Ship 2.SoH'))).toBe(true);
    await t.s.newDesign('New');
    await new ClaudeSaves(t.s).save({ kind: 'save', path: at('Ship.SoH') });
    expect(t.bridge.questions).toHaveLength(1);
  });

  it('Claude is told what waits for the user, then how it ended, and never saves twice for it', async () => {
    writeFileSync(at('Other.SoH'), other);
    let answer!: () => void;
    t.bridge.askGate = new Promise<void>((r) => (answer = r));
    const claude = new ClaudeSaves(t.s, 5);
    const cmd = { kind: 'save', path: at('Other.SoH') } as const;
    const waits = T.waitsQuestion(T.wantsReplace('Other.SoH'), [T.replace, T.dontReplace]);
    expect(await claude.save(cmd)).toEqual({ ok: false, text: T.saveWaiting(waits) });
    expect(await claude.save({ kind: 'save' })).toEqual({ ok: false, text: T.saveBehind(waits) });
    expect(await claude.save(cmd)).toEqual({ ok: false, text: T.saveWaiting(waits) });
    answer();
    await settle();
    expect(await claude.save(cmd)).toEqual({ ok: false, text: T.notReplaced(at('Other.SoH')) });
    expect(t.bridge.questions).toHaveLength(1);
    // Told once: the next call asks anew.
    await claude.save(cmd);
    expect(t.bridge.questions).toHaveLength(2);
  });

  it('a save that failed with nothing asked never says the user did it', async () => {
    const r = await new ClaudeSaves(t.s).save({ kind: 'save', path: at('Ship.final.SoH') });
    expect(r).toEqual({ ok: false, text: T.saveFailed(TEXT.finalize.notForSave('Ship.final.SoH')) });
  });
});

describe('a copy', () => {
  it('is written whole, and the design keeps its file and its unsaved changes', async () => {
    await move(t);
    const r = await new ClaudeSaves(t.s).save({ kind: 'save', path: at('Stop 1.SoH'), copy: true });
    expect(r).toEqual({ ok: true, text: TEXT.claude.copied(at('Stop 1.SoH'), at('Ship.SoH')) });
    expect([t.s.path, t.s.dirty]).toEqual([at('Ship.SoH'), true]);
    expect(await t.s.save()).toBe(true);
    expect(readFileSync(at('Ship.SoH')).equals(readFileSync(at('Stop 1.SoH')))).toBe(true);
    // The copy is the design's own: made again with nothing asked.
    await move(t);
    expect(await t.s.saveCopy(at('Stop 1.SoH'))).toBe(true);
    expect(t.bridge.questions).toEqual([]);
  });

  it('in another folder leaves the design where it is, and one over its own file is a save', async () => {
    const there = join(base, 'elsewhere');
    mkdirSync(there);
    main.saveAs.push(join(there, 'Copy.SoH'));
    await move(t);
    expect(await t.s.saveCopy()).toBe(true);
    expect(readFileSync(join(there, 'Copy.SoH')).length).toBeGreaterThan(100);
    expect([t.s.path, t.s.dirty]).toEqual([at('Ship.SoH'), true]);
    expect(await t.s.saveCopy(at('Ship.SoH'))).toBe(true);
    expect(t.s.dirty).toBe(false);
  });

  it('of a design with no file leaves it without one', async () => {
    await t.s.newDesign('New');
    expect(await t.s.saveCopy(at('Copy.SoH'))).toBe(true);
    expect(t.s.path).toBeNull();
  });
});

describe("the boxes of Claude's tools", () => {
  const T = TEXT.claude;
  it('opening its own file again over unsaved changes names what Claude wants', async () => {
    await move(t);
    expect(await t.s.openPath(at('Ship.SoH'), true)).toBe(false);
    expect(t.bridge.questions).toEqual([{ title: T.asks, message: T.wantsOpen('Ship.SoH'), detail: T.openUnsaved('Ship'), buttons: [T.saveAndOpen, T.openUnsavedAnyway, T.dontOpen], cancelId: 2, defaultId: 2 }]);
    t.bridge.questions.length = 0;
    await t.s.openPath(at('Ship.SoH'));
    expect(t.bridge.questions[0]!.message).toBe(TEXT.replaceAsk('Ship'));
  });

  it('a question over an opening or a finalize of Claude\'s starts with who asks and what for; the user\'s own stay as they are', () => {
    const q = { message: 'Restore it?', detail: 'More.', buttons: ['a', 'b'], cancelId: 1 };
    expect(asClaudes(q, at('A.SoH'), null, 'Ship')).toEqual({ ...q, title: T.asks, message: T.wantsOpen('A.SoH'), detail: 'Restore it?\n\nMore.' });
    expect(asClaudes(q, null, { kind: 'finalize' }, 'Ship')!.message).toBe(T.wantsFinalize('Ship'));
    expect(asClaudes(q, null, { kind: 'save' }, 'Ship')).toBeNull();
    expect(asClaudes(q, null, null, 'Ship')).toBeNull();
  });
});
