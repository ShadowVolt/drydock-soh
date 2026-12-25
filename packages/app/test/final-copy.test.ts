// SPDX-License-Identifier: MIT
// The final copy beside the design (Systems S1 Task 7): Name.final.SoH written whole or not at all, a record of both
// files' hashes in the app's data folder, a question before a copy changed outside Drydock is replaced, and `current`
// saying whether the copy on disk was made from the design now on disk.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { open } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FinalCopies, finalPathOf } from '../src/main/final-copy';
import { hashBytes, writeFileAtomic } from '../src/main/file-guard';
import type { TabId } from '../src/main/tabs';
import type { QuestionOptions } from '../src/shared/question';
import { TEXT } from '../src/shared/text';

const T1 = 1 as TabId;
const T2 = 2 as TabId;
let dir: string;
let asked: { tab: TabId; q: QuestionOptions }[];
let answer: number;

const bytes = (s: string): Uint8Array => new TextEncoder().encode(s);
const make = (o: Partial<ConstructorParameters<typeof FinalCopies>[0]> = {}): FinalCopies =>
  new FinalCopies({
    file: join(dir, 'data', 'final-copies.json'),
    ask: async (tab, q) => {
      asked.push({ tab, q });
      return answer;
    },
    ...o,
  });

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'final-copy-'));
  mkdirSync(join(dir, 'ships'));
  asked = [];
  answer = 1;
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

/** A design file in `folder` with `text` as its bytes. */
function design(text = 'design v1', folder = 'ships', name = 'Runner.SoH'): string {
  const p = join(dir, folder, name);
  writeFileSync(p, text);
  return p;
}

describe('the final copy', () => {
  it('writes beside the design and records both hashes', async () => {
    const d = design();
    const copies = make();
    const r = await copies.write(T1, d, bytes('final v1'));
    expect(r).toEqual({ ok: true, path: join(dir, 'ships', 'Runner.final.SoH') });
    expect(finalPathOf(d)).toBe(join(dir, 'ships', 'Runner.final.SoH'));
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('final v1');
    const rec = JSON.parse(readFileSync(join(dir, 'data', 'final-copies.json'), 'utf8')) as { records: { final: string; source: string }[] };
    expect(rec.records).toHaveLength(1);
    expect(rec.records[0]).toMatchObject({ final: hashBytes(bytes('final v1')), source: hashBytes(bytes('design v1')) });
    expect(await copies.current(d)).toBe(join(dir, 'ships', 'Runner.final.SoH'));
    // A new FinalCopies reads the same record: the app's next run knows the copy.
    expect(await make().current(d)).toBe(join(dir, 'ships', 'Runner.final.SoH'));
    // Writing again over Drydock's own copy asks nothing.
    expect((await copies.write(T1, d, bytes('final v2'))).ok).toBe(true);
    expect(asked).toEqual([]);
  });

  it('a copy changed outside Drydock asks first, and No keeps it', async () => {
    const d = design();
    const copies = make();
    await copies.write(T1, d, bytes('final v1'));
    writeFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'edited in the game designer');
    answer = 1;
    const kept = await copies.write(T1, d, bytes('final v2'));
    expect(kept).toEqual({ ok: false, text: TEXT.finalize.kept('Runner.final.SoH') });
    expect(asked).toHaveLength(1);
    expect(asked[0]!.tab).toBe(T1);
    expect(asked[0]!.q.message).toBe(TEXT.finalize.changedAsk('Runner.final.SoH'));
    expect(asked[0]!.q.buttons).toEqual([TEXT.finalize.replace, TEXT.finalize.keep]);
    expect(asked[0]!.q.cancelId).toBe(1);
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('edited in the game designer');
    expect(await copies.current(d)).toBeNull();
    // Yes replaces it.
    answer = 0;
    expect((await copies.write(T1, d, bytes('final v2'))).ok).toBe(true);
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('final v2');
    // A file of that name Drydock never wrote is asked about too.
    const other = design('other', 'ships', 'Other.SoH');
    writeFileSync(join(dir, 'ships', 'Other.final.SoH'), 'hand made');
    answer = 1;
    expect((await copies.write(T1, other, bytes('x'))).ok).toBe(false);
    expect(readFileSync(join(dir, 'ships', 'Other.final.SoH'), 'utf8')).toBe('hand made');
  });

  it('while the Replace question is open: a design saved meanwhile is refused, and the old design is never written', async () => {
    // Final review I2: the re-check of the design after the answer (final-copy.ts write).
    const d = design();
    await make().write(T1, d, bytes('final v1'));
    writeFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'edited in the game designer');
    const copies = make({
      ask: async (tab, q) => {
        asked.push({ tab, q });
        writeFileSync(d, 'design v2');   // saved in Drydock while the question waits
        return 0;
      },
    });
    const r = await copies.write(T1, d, bytes('final of v1'), { source: hashBytes(bytes('design v1')) });
    expect(r).toEqual({ ok: false, text: TEXT.finalize.designChanged('Runner.SoH') });
    expect(asked).toHaveLength(1);
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('edited in the game designer');
    expect(await copies.current(d)).toBeNull();
  });

  it('while the Replace question is open: a link put in the copy\'s place is refused, and nothing is written through it', async () => {
    // Final review I2: the re-check of the copy's path after the answer. A folder link (a junction on Windows, which
    // needs no right to make) stands in for any link.
    const d = design();
    await make().write(T1, d, bytes('final v1'));
    const copy = join(dir, 'ships', 'Runner.final.SoH');
    writeFileSync(copy, 'edited in the game designer');
    const elsewhere = join(dir, 'elsewhere');
    mkdirSync(elsewhere);
    const copies = make({
      ask: async (tab, q) => {
        asked.push({ tab, q });
        rmSync(copy);
        symlinkSync(elsewhere, copy, 'junction');
        return 0;
      },
    });
    const r = await copies.write(T1, d, bytes('final v2'));
    expect(r).toEqual({ ok: false, text: TEXT.finalize.link('Runner.final.SoH') });
    expect(asked).toHaveLength(1);
    expect(readdirSync(elsewhere)).toEqual([]);
    expect(lstatSync(copy).isSymbolicLink()).toBe(true);
  });

  it('current is null after the design is edited and saved, and after the copy is deleted', async () => {
    const d = design();
    const copies = make();
    await copies.write(T1, d, bytes('final v1'));
    expect(await copies.current(d)).not.toBeNull();
    writeFileSync(d, 'design v2');
    expect(await copies.current(d)).toBeNull();
    writeFileSync(d, 'design v1');
    expect(await copies.current(d)).not.toBeNull();
    rmSync(join(dir, 'ships', 'Runner.final.SoH'));
    expect(await copies.current(d)).toBeNull();
    // A design with no record has none.
    expect(await copies.current(design('x', 'ships', 'Never.SoH'))).toBeNull();
  });

  it('a full disk leaves the old copy and no temporary file', async () => {
    const d = design();
    const full = Object.assign(new Error('ENOSPC: no space left on device, write'), { code: 'ENOSPC' });
    const copies = make({
      write: (p, b) => writeFileAtomic(p, b, {
        fs: {
          open: async (tmp) => {
            const fh = await open(tmp, 'w');
            return { writeFile: async () => Promise.reject(full), sync: () => fh.sync(), close: () => fh.close() };
          },
        },
      }),
    });
    await make().write(T1, d, bytes('final v1'));
    const r = await copies.write(T1, d, bytes('final v2'));
    expect(r.ok).toBe(false);
    if (r.ok) return;
    expect(r.text).toBe(TEXT.finalize.writeFailed('Runner.final.SoH', 'The disk is full.'));
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('final v1');
    expect(readdirSync(join(dir, 'ships')).sort()).toEqual(['Runner.SoH', 'Runner.final.SoH']);
    // The record still names the old copy, which is current.
    expect(await copies.current(d)).toBe(join(dir, 'ships', 'Runner.final.SoH'));
  });

  it('a link is refused', async (ctx) => {
    const d = design();
    const elsewhere = join(dir, 'elsewhere.SoH');
    writeFileSync(elsewhere, 'someone else');
    try {
      symlinkSync(elsewhere, join(dir, 'ships', 'Runner.final.SoH'), 'file');
    } catch {
      ctx.skip(); // this system won't make a link here (Windows without the right)
      return;
    }
    const copies = make();
    const r = await copies.write(T1, d, bytes('final'));
    expect(r).toEqual({ ok: false, text: TEXT.finalize.link('Runner.final.SoH') });
    expect(readFileSync(elsewhere, 'utf8')).toBe('someone else');
    expect(asked).toEqual([]);
    expect(await copies.current(d)).toBeNull();
  });

  it('a folder link (a junction on Windows, which needs no right to make) is refused before any question', async () => {
    const d = design();
    const elsewhere = join(dir, 'elsewhere');
    mkdirSync(elsewhere);
    symlinkSync(elsewhere, join(dir, 'ships', 'Runner.final.SoH'), 'junction');
    const r = await make().write(T1, d, bytes('final'));
    expect(r).toEqual({ ok: false, text: TEXT.finalize.link('Runner.final.SoH') });
    expect(readdirSync(elsewhere)).toEqual([]);
    expect(asked).toEqual([]);
    expect(await make().current(d)).toBeNull();
  });

  it('a folder in its place is refused', async () => {
    const d = design();
    mkdirSync(join(dir, 'ships', 'Runner.final.SoH'));
    const r = await make().write(T1, d, bytes('final'));
    expect(r).toEqual({ ok: false, text: TEXT.finalize.notAFile('Runner.final.SoH') });
  });

  it('a plan for an older state of the design is never written', async () => {
    const d = design('design v1');
    const planned = hashBytes(readFileSync(d));
    writeFileSync(d, 'design v2'); // saved again (or changed elsewhere) after the plan was made
    const copies = make();
    const r = await copies.write(T1, d, bytes('final of v1'), { source: planned });
    expect(r).toEqual({ ok: false, text: TEXT.finalize.designChanged('Runner.SoH') });
    expect(existsSync(join(dir, 'ships', 'Runner.final.SoH'))).toBe(false);
    // The plan of the design as it is now is written.
    expect((await copies.write(T1, d, bytes('final of v2'), { source: hashBytes(bytes('design v2')) })).ok).toBe(true);
  });

  it('a folder the tab may not write is refused before anything is read or written', async () => {
    const d = design();
    const copies = make({ mayWrite: async () => false });
    const r = await copies.write(T1, d, bytes('final'));
    expect(r).toEqual({ ok: false, text: TEXT.finalize.notAllowed('Runner.final.SoH') });
    expect(existsSync(join(dir, 'ships', 'Runner.final.SoH'))).toBe(false);
  });

  it('a design the tab may write gets its final copy beside it, though no grant names the copy (no project folder)', async () => {
    // The final fix wave's smoke finding: a design opened with no project folder is granted alone, so the copy beside it
    // was refused. The copy's path is made from the tab's own design, so the design's grant covers it.
    const d = design();
    const asked: string[] = [];
    const copies = make({ mayWrite: async (_t, p) => (asked.push(p), p === d) });
    expect(await copies.write(T1, d, bytes('final'))).toEqual({ ok: true, path: join(dir, 'ships', 'Runner.final.SoH') });
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('final');
    expect(asked).toContain(d);
  });

  it('two tabs with designs of the same name in two folders keep their own records', async () => {
    mkdirSync(join(dir, 'other'));
    const a = design('a', 'ships');
    const b = design('b', 'other');
    const copies = make();
    await copies.write(T1, a, bytes('final a'));
    await copies.write(T2, b, bytes('final b'));
    expect(await copies.current(a)).toBe(join(dir, 'ships', 'Runner.final.SoH'));
    expect(await copies.current(b)).toBe(join(dir, 'other', 'Runner.final.SoH'));
    // Writing one again changes nothing of the other's.
    await copies.write(T1, a, bytes('final a2'));
    expect(await copies.current(b)).toBe(join(dir, 'other', 'Runner.final.SoH'));
    expect(asked).toEqual([]);
  });

  it('two writes of one copy at once: the second is refused', async () => {
    const d = design();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const copies = make({ write: async (p, b) => { await held; await writeFileAtomic(p, b); } });
    const first = copies.write(T1, d, bytes('one'));
    const second = await copies.write(T2, d, bytes('two'));
    expect(second).toEqual({ ok: false, text: TEXT.finalize.busy });
    release();
    expect((await first).ok).toBe(true);
    expect(readFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'utf8')).toBe('one');
  });

  it('a design opened from a final copy is refused in words, and nothing is written', async () => {
    const d = design('a final copy', 'ships', 'Runner.final.SoH');
    for (const path of [d, join(dir, 'ships', 'Other.FINAL.soh')]) {
      const r = await make().write(T1, path, bytes('final of a final'));
      expect(r).toEqual({ ok: false, text: TEXT.finalize.isFinalCopy(path === d ? 'Runner.final.SoH' : 'Other.FINAL.soh') });
    }
    expect(readdirSync(join(dir, 'ships'))).toEqual(['Runner.final.SoH']);
    expect(existsSync(join(dir, 'data', 'final-copies.json'))).toBe(false);
    expect(asked).toEqual([]);
  });

  it('recorded names the copy Drydock wrote, its hash and the design\'s, without reading the copy; null once the design changes', async () => {
    const d = design();
    const copies = make();
    await copies.write(T1, d, bytes('final v1'));
    const copy = join(dir, 'ships', 'Runner.final.SoH');
    expect(await copies.recorded(d)).toEqual({ path: copy, final: hashBytes(bytes('final v1')), source: hashBytes(new Uint8Array(readFileSync(d))) });
    // The copy changed since: the record still names what Drydock wrote, and the caller's read finds the difference.
    writeFileSync(copy, 'changed');
    expect(await copies.recorded(d)).toEqual({ path: copy, final: hashBytes(bytes('final v1')), source: hashBytes(new Uint8Array(readFileSync(d))) });
    expect(await copies.current(d)).toBeNull();
    writeFileSync(d, 'design v2');
    expect(await copies.recorded(d)).toBeNull();
  });

  it('a damaged record file reads as empty', async () => {
    const d = design();
    mkdirSync(join(dir, 'data'));
    for (const junk of ['{ not json', '[1,2,3]', '{"records": "x"}', '{"records": [{"design": 3}]}', '']) {
      writeFileSync(join(dir, 'data', 'final-copies.json'), junk);
      const copies = make();
      expect(await copies.current(d)).toBeNull();
      // A copy there is then one Drydock can't vouch for: it asks.
      writeFileSync(join(dir, 'ships', 'Runner.final.SoH'), 'old');
      answer = 0;
      expect((await copies.write(T1, d, bytes('new'))).ok).toBe(true);
      expect(await copies.current(d)).toBe(join(dir, 'ships', 'Runner.final.SoH'));
    }
    expect(asked).toHaveLength(5);
  });

  it('keeps the newest 200 records', async () => {
    const copies = make();
    for (let i = 0; i < 205; i++) await copies.write(T1, design(`d${i}`, 'ships', `S${i}.SoH`), bytes(`f${i}`));
    const rec = JSON.parse(readFileSync(join(dir, 'data', 'final-copies.json'), 'utf8')) as { records: unknown[] };
    expect(rec.records).toHaveLength(200);
    expect(await copies.current(join(dir, 'ships', 'S0.SoH'))).toBeNull();
    expect(await copies.current(join(dir, 'ships', 'S204.SoH'))).not.toBeNull();
  });
});
