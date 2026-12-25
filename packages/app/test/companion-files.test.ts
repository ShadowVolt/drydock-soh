// SPDX-License-Identifier: MIT
import { NOTES_UNREAD as OWN_NOTES_UNREAD } from '../src/shared/notes-unread';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { CompanionCopies, keepTakenOut, NOTES_UNREAD, splitSoh, withCompanion } from '@drydock-soh/tools';
import { companionFor, insideFor, retireCompanion } from '../src/main/companion-files';
import { TEXT } from '../src/shared/text';

let dir: string;
let A: string;
let copies: CompanionCopies;
const design = api.saveDesign(api.newDesign('spacecraft', 'A'));
const named = (name: string): string => api.writeCompanion({ ...api.EMPTY_COMPANION, names: { 4: name } } as never);
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'drydock-companion-'));
  A = join(dir, 'A.SoH');
  copies = new CompanionCopies(join(dir, 'kept'));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const c = (text: string | null, more: { unreadable?: boolean; unkept?: boolean } = {}) => ({ text, overExisting: '{}', unreadable: false, ...more });
/** The file with a byte of its block changed, or as a version this Drydock doesn't know. */
const spoiled = (at: number, to: number): Uint8Array => {
  const f = withCompanion(design, named('Bridge'));
  f[design.length + at] = to;
  return f;
};

describe('which companion a design opens with', () => {
  it("the one in the file wins over the PC's copy and a file beside it, and the design's bytes come back as they were", async () => {
    await copies.keep(A, named('Copy'), true);
    writeFileSync(api.companionPathOf(A), named('Beside'));
    const f = await companionFor(A, withCompanion(design, named('Bridge')), copies);
    expect(f).toMatchObject({ companionText: named('Bridge'), inside: true, follows: false });
    expect(Buffer.compare(f.design, design)).toBe(0);
  });

  it('a file without one: the copy is offered, the file beside an older ship is read, and of the two the newer is taken', async () => {
    expect(await companionFor(A, design, copies)).toMatchObject({ companionText: null, inside: false });
    await copies.keep(A, named('Copy'), true, 5000);
    expect(await companionFor(A, design, copies)).toMatchObject({ companionText: null, lost: { why: 'outside', text: named('Copy'), savedAt: 5000 } });
    writeFileSync(api.companionPathOf(A), named('Beside'));
    expect((await companionFor(A, design, copies)).companionText).toBe(named('Beside'));
    utimesSync(api.companionPathOf(A), 1, 1);
    expect((await companionFor(A, design, copies)).companionText).toBe(named('Copy'));
  });

  it('a damaged one is said and the copy offered; a newer one is kept as it is', async () => {
    expect(await companionFor(A, spoiled(30, 255), copies)).toMatchObject({ companionText: null, block: null, lost: { why: 'damaged', text: null } });
    const newer = await companionFor(A, spoiled(11, 9), copies);
    expect(newer).toMatchObject({ companionUnread: TEXT.companion.newer, inside: true });
    expect(await insideFor(A, c(null, { unreadable: true }), null, newer.block, process.platform)).toMatchObject({ block: newer.block, whole: false, lost: false });
    expect(await insideFor(A, c(null, { unreadable: true, unkept: true }), null, newer.block, process.platform)).toMatchObject({ block: newer.block, lost: true });
  });
});

describe('notes that a save would take out of a file', () => {
  // Older copies are known by these words, so text.ts keeps them as they are; with the other words there is nothing to hold them to.
  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)("text.ts and the tools name the same words for notes that couldn't be read", () => {
    expect(OWN_NOTES_UNREAD).toBe(NOTES_UNREAD);
  });

  it("what a recovery copy says when the notes couldn't be read is never a block to carry on", async () => {
    expect(await companionFor(join(dir, 'A.recovery.SoH'), withCompanion(design, NOTES_UNREAD, true), null)).toMatchObject({ companionText: NOTES_UNREAD, block: null });
  });

  it("a file beside the ship that is newer than the PC's copy doesn't replace that copy for good", async () => {
    await copies.keep(A, named('Copy'), true, 5000);
    writeFileSync(api.companionPathOf(A), named('Beside'));
    const f = await companionFor(A, design, copies);
    expect(f).toMatchObject({ companionText: named('Beside'), follows: false });
    await copies.keep(A, named('Now'), f.follows, 6000);
    const texts = await Promise.all((await copies.list()).map(async (x) => (await copies.read(x.id))!.text));
    expect(texts).toEqual([named('Now'), named('Copy')]);
  });

  it('are kept on this PC first: those that can be read as the copy, damaged and newer ones as they are', async () => {
    const f = withCompanion(design, named('Bridge')), mine = splitSoh(f).block;
    expect(await keepTakenOut(A, f, mine, copies)).toBeNull();
    expect(await keepTakenOut(A, design, null, copies)).toBeNull();
    expect(await keepTakenOut(A, f, null, copies)).toEqual({ unread: null, had: false });
    expect(await keepTakenOut(A, f, null, copies)).toEqual({ unread: null, had: true });
    expect((await copies.find(A))!.text).toBe(named('Bridge'));
    for (const bad of [spoiled(30, 255), spoiled(11, 9)]) {
      const r = await keepTakenOut(A, bad, mine, copies);
      expect(Buffer.compare(readFileSync(r!.unread!), bad.subarray(design.length))).toBe(0);
    }
  });

  it('a ship has five earlier copies and five unreadable ones at most', async () => {
    for (let n = 1; n <= 9; n++) {
      await copies.keep(A, named(`Deck ${n}`), false, n * 1000);
      await copies.keepBlock(A, new Uint8Array([n]));
    }
    expect((await copies.list()).map((x) => x.savedAt)).toEqual([9000, 8000, 7000, 6000, 5000, 4000]);
    expect(readdirSync(copies.dir).filter((n) => n.endsWith('.block'))).toHaveLength(5);
  });
});

describe('a save of a ship with a companion file beside it', () => {
  it('takes it in and renames it, never over an older one', async () => {
    const beside = api.companionPathOf(A);
    writeFileSync(beside, named('Beside'));
    writeFileSync(`${beside}.old`, 'older');
    expect(await insideFor(A, c(named('Now')), beside, null, process.platform)).toMatchObject({ text: named('Now'), retires: true, notes: [], lost: false });
    expect(await retireCompanion(A, beside, process.platform)).toEqual([TEXT.companion.takenIn('A.drydock.json', 'A.drydock.json.old2')]);
    expect([existsSync(beside), readFileSync(`${beside}.old`, 'utf8'), readFileSync(`${beside}.old2`, 'utf8')]).toEqual([false, 'older', named('Beside')]);
  });

  it('one that could not be read is left alone; with nothing to keep, another design\'s is kept from being read for this one', async () => {
    const beside = api.companionPathOf(A);
    writeFileSync(beside, 'not json');
    expect(await insideFor(A, c(null, { unreadable: true }), beside, null, process.platform)).toMatchObject({ text: null, block: null, retires: false, notes: [TEXT.companion.leftAlone(beside)] });
    expect(await insideFor(A, c(null), null, null, process.platform)).toMatchObject({ text: '{}', retires: true });
  });
});

describe('the copies on this PC', () => {
  it('a save of another companion moves the copy there aside; the list has both, the newest first', async () => {
    await copies.keep(A, named('First'), true, 1000);
    await copies.keep(A, named('Second'), true, 2000);
    expect((await copies.list()).map((x) => [x.ship, x.savedAt])).toEqual([[A, 2000]]);
    await copies.keep(A, null, false, 3000);
    expect(await copies.find(A)).toBeNull();
    await copies.keep(A, named('Third'), false, 4000);
    const all = await copies.list();
    expect(all.map((x) => x.savedAt)).toEqual([4000, 2000]);
    expect((await copies.read(all[1]!.id))?.text).toBe(named('Second'));
    expect(await copies.read('../A.SoH')).toBeNull();
    expect(readdirSync(copies.dir)).toHaveLength(2);
  });
});

it("the game's part of a file with notes inside is the file without them", () => {
  const f = withCompanion(design, named('Bridge'));
  expect(Buffer.compare(f.subarray(0, design.length), design)).toBe(0);
  expect(splitSoh(design)).toMatchObject({ is: 'none', text: null, block: null });
});
