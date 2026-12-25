// SPDX-License-Identifier: MIT
// The final copy (Systems S1 Task 7): Finalize's result, written as Name.final.SoH beside the design. A .SoH has no
// field saying which design a final copy came from, so the app keeps a small record in its data folder: for each
// design file, the SHA-256 of the final copy Drydock wrote and of the design file it was made from. With it Drydock
// can tell a copy changed outside it (asked about before it is replaced) and whether the copy on disk was made from
// the design now on disk (`current`, which the library save needs).
//
// The copy is written by writeFileAtomic (a temporary file beside it, flushed, renamed over it), so a full disk or a
// held file leaves the old copy whole and no temporary file. A link in the copy's place is refused, never followed.
import { lstat, mkdir, readFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { saveReason, TEXT } from '../shared/text';
import type { QuestionOptions } from '../shared/question';
import { splitSoh } from '@drydock-soh/tools';
import { hashBytes, systemSaid, writeFileAtomic, writeFileAtomicSync, type SaveError } from './file-guard';
import type { TabId } from './tabs';

/** What the record holds of one final copy: the SHA-256 of the copy Drydock wrote, and of the design file it was made from. */
export interface FinalRecord {
  readonly final: string;
  readonly source: string;
}

/** The records kept: the newest this many. */
export const FINAL_RECORDS_KEPT = 200;

/** The largest record file read; one past it reads as empty. */
const MAX_RECORD_BYTES = 4 * 1024 * 1024;

/** The largest design or final copy read to hash it: 64 MiB, past any design the game takes. */
const MAX_DESIGN_BYTES = 64 * 1024 * 1024;
/** The largest file with Drydock's notes behind the design. */
const MAX_WITH_NOTES_BYTES = 2 * MAX_DESIGN_BYTES;

/** The final copy's path for a design: Name.final.SoH in the design's folder ("Runner.SoH" gives "Runner.final.SoH"). */
export function finalPathOf(design: string): string {
  const name = basename(design).replace(/\.soh$/i, '');
  return join(dirname(design), `${name}.final.SoH`);
}

interface Stored extends FinalRecord {
  /** The design file's path, as resolve gives it. */
  readonly design: string;
}

const HEX64 = /^[0-9a-f]{64}$/;

/** The records in a record file's text: an empty list for anything not of the right shape, entry by entry. */
function recordsOf(text: string): Stored[] {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return [];
  }
  const list = raw !== null && typeof raw === 'object' && !Array.isArray(raw) ? (raw as { records?: unknown }).records : null;
  if (!Array.isArray(list)) return [];
  const out: Stored[] = [];
  for (const r of list) {
    if (r === null || typeof r !== 'object') continue;
    const { design, final, source } = r as Record<string, unknown>;
    if (typeof design !== 'string' || design === '' || design.length > 4096) continue;
    if (typeof final !== 'string' || !HEX64.test(final) || typeof source !== 'string' || !HEX64.test(source)) continue;
    out.push({ design, final, source });
  }
  return out.slice(-FINAL_RECORDS_KEPT);
}

const missing = (e: unknown): boolean => {
  const code = (e as NodeJS.ErrnoException | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

/** What is at a path, without following a link: nothing, a plain file, a link, or something else. */
async function kindAt(path: string): Promise<'none' | 'file' | 'link' | 'other'> {
  try {
    const s = await lstat(path);
    if (s.isSymbolicLink()) return 'link';
    return s.isFile() ? 'file' : 'other';
  } catch (e) {
    if (missing(e)) return 'none';
    throw e;
  }
}

/** The SHA-256 of a plain file's bytes, or null when it isn't one, is too large or can't be read. */
async function hashOfFile(path: string): Promise<string | null> {
  try {
    const s = await lstat(path);
    if (!s.isFile() || s.isSymbolicLink() || s.size > MAX_DESIGN_BYTES) return null;
    return hashBytes(await readFile(path));
  } catch {
    return null;
  }
}

/**
 * The SHA-256 of the design in a design's file: of the bytes the game reads, as the document worker has it. The notes Drydock
 * keeps behind them change nothing of a final copy, so one stays good when only they do.
 */
async function hashOfDesign(path: string): Promise<string | null> {
  try {
    const s = await lstat(path);
    if (!s.isFile() || s.isSymbolicLink() || s.size > MAX_WITH_NOTES_BYTES) return null;
    const { design } = splitSoh(new Uint8Array(await readFile(path)));
    return design.length > MAX_DESIGN_BYTES ? null : hashBytes(design);
  } catch {
    return null;
  }
}

export class FinalCopies {
  private records: Stored[] | null = null;
  /** The final copies being written now, by path: one write of a copy at a time, across tabs. */
  private readonly writing = new Set<string>();
  private readonly platform: NodeJS.Platform;

  constructor(
    private readonly o: {
      /** The record file, in the app's data folder. */
      file: string;
      /** The in-app question over the tab (the tab handler's ask). */
      ask(tab: TabId, q: QuestionOptions): Promise<number>;
      /** How the copy is written; writeFileAtomic by default (the tests make a disk that fills up). */
      write?: typeof writeFileAtomic;
      /**
       * Whether the tab may write this path (its PathGrants); left out, every path may be written. The copy may be written
       * when the tab may write it or its design: its path is made here from the design's, beside it.
       */
      mayWrite?(tab: TabId, path: string): Promise<boolean>;
      platform?: NodeJS.Platform;
    },
  ) {
    this.platform = o.platform ?? process.platform;
  }

  /** A design path as the records key it: resolved, and in lower case on Windows, whose paths ignore case. */
  private key(design: string): string {
    const abs = resolve(design);
    return this.platform === 'win32' ? abs.toLowerCase() : abs;
  }

  private async load(): Promise<Stored[]> {
    if (this.records) return this.records;
    let text = '';
    try {
      const s = await lstat(this.o.file);
      if (s.isFile() && s.size <= MAX_RECORD_BYTES) text = await readFile(this.o.file, 'utf8');
    } catch {
      // No record file yet, or one that can't be read: no records.
    }
    this.records = recordsOf(text);
    return this.records;
  }

  private recordOf(list: readonly Stored[], design: string): Stored | undefined {
    const k = this.key(design);
    return list.find((r) => this.key(r.design) === k);
  }

  /** Keeps `rec` as the design's record, newest last, at most FINAL_RECORDS_KEPT, and writes the record file. */
  private async keep(rec: Stored): Promise<void> {
    const k = this.key(rec.design);
    const list = (await this.load()).filter((r) => this.key(r.design) !== k);
    list.push(rec);
    this.records = list.slice(-FINAL_RECORDS_KEPT);
    try {
      await mkdir(dirname(this.o.file), { recursive: true });
      writeFileAtomicSync(this.o.file, Buffer.from(`${JSON.stringify({ version: 1, records: this.records }, null, 1)}\n`));
    } catch {
      // The copy is written; without its record Drydock asks before replacing it next time, which is the safe side.
    }
  }

  /**
   * Writes `bytes` as the design's final copy (finalPathOf). Refused, with one sentence and nothing written: a path the
   * tab may not write; a link or a folder in the copy's place; a copy there that isn't the one Drydock last wrote,
   * unless the user says to replace it; `o.source` given and the design on disk no longer the one the plan was made
   * from; a write of the same copy already running; a design that is itself a final copy (Name.final.SoH). A failed write leaves the old copy whole and no temporary file,
   * and the record as it was.
   */
  async write(tab: TabId, design: string, bytes: Uint8Array, o: { readonly source?: string } = {}): Promise<{ ok: true; path: string } | { ok: false; text: string }> {
    const abs = resolve(design);
    // A design opened from a final copy isn't finalized again (it would write X.final.final.SoH), as finalize_design refuses.
    if (/\.final\.soh$/i.test(basename(abs))) return { ok: false, text: TEXT.finalize.isFinalCopy(basename(abs)) };
    const path = finalPathOf(abs);
    const file = basename(path);
    const busyKey = this.key(path);
    if (this.writing.has(busyKey)) return { ok: false, text: TEXT.finalize.busy };
    this.writing.add(busyKey);
    try {
      // A design opened with no project folder is granted alone: its copy, named from it and beside it, goes with it.
      if (this.o.mayWrite && !(await this.o.mayWrite(tab, path)) && !(await this.o.mayWrite(tab, abs))) return { ok: false, text: TEXT.finalize.notAllowed(file) };
      let kind: Awaited<ReturnType<typeof kindAt>>;
      try {
        kind = await kindAt(path);
      } catch (e) {
        return { ok: false, text: TEXT.finalize.unreadable(file, saveReason({ code: (e as NodeJS.ErrnoException).code ?? '', said: systemSaid(e) }, this.platform)) };
      }
      if (kind === 'link') return { ok: false, text: TEXT.finalize.link(file) };
      if (kind === 'other') return { ok: false, text: TEXT.finalize.notAFile(file) };
      // The design as it is on disk now: the plan must be of it, and the record names it.
      const source = await hashOfDesign(abs);
      if (source === null || (o.source !== undefined && o.source !== source)) return { ok: false, text: TEXT.finalize.designChanged(basename(abs)) };
      if (kind === 'file') {
        const there = await hashOfFile(path);
        const rec = this.recordOf(await this.load(), abs);
        if (there === null || rec?.final !== there) {
          const pick = await this.o.ask(tab, {
            type: 'warning',
            message: TEXT.finalize.changedAsk(file),
            detail: TEXT.finalize.changedDetail,
            buttons: [TEXT.finalize.replace, TEXT.finalize.keep],
            defaultId: 1,
            cancelId: 1,
          });
          if (pick !== 0) return { ok: false, text: TEXT.finalize.kept(file) };
          // The user's answer took time: the copy must still not be a link, and the design still the one planned.
          const again = await kindAt(path).catch(() => 'other' as const);
          if (again === 'link') return { ok: false, text: TEXT.finalize.link(file) };
          if (again === 'other') return { ok: false, text: TEXT.finalize.notAFile(file) };
          if ((await hashOfDesign(abs)) !== source) return { ok: false, text: TEXT.finalize.designChanged(basename(abs)) };
        }
      }
      try {
        await (this.o.write ?? writeFileAtomic)(path, bytes);
      } catch (e) {
        const err = (e ?? {}) as SaveError;
        const why = saveReason({ ...(err.failure === undefined ? {} : { failure: err.failure }), code: err.code ?? '', ...(err.folder === undefined ? {} : { folder: err.folder }), said: systemSaid(e) }, this.platform);
        return { ok: false, text: TEXT.finalize.writeFailed(file, why) };
      }
      await this.keep({ design: abs, final: hashBytes(bytes), source });
      return { ok: true, path };
    } finally {
      this.writing.delete(busyKey);
    }
  }

  /**
   * The final copy's path when it was made from the design now on disk: the record's design hash is the file's, and
   * the copy there is a plain file with the hash Drydock wrote. Null otherwise (no record, the design saved since, the
   * copy deleted or changed, a link in its place).
   */
  async current(design: string): Promise<string | null> {
    const rec = await this.recorded(design);
    if (rec === null) return null;
    if ((await kindAt(rec.path).catch(() => 'other' as const)) !== 'file') return null;
    return (await hashOfFile(rec.path)) === rec.final ? rec.path : null;
  }

  /** Whether `bytes`, read from `path`, are a final copy as Drydock wrote it there. */
  async wrote(path: string, bytes: Uint8Array): Promise<boolean> {
    if (!/\.final\.soh$/i.test(path)) return false;
    const [at, hash] = [this.key(resolve(path)), hashBytes(bytes)];
    return (await this.load()).some((r) => r.final === hash && this.key(finalPathOf(r.design)) === at);
  }

  /**
   * The final copy on record for the design now on disk: its path, the SHA-256 of the bytes Drydock wrote there, and
   * of the design file it was made from (`source`, the design file's hash now), when the record's design hash is the
   * design file's. The copy itself isn't read: a caller that sends it reads its bytes once and checks them against
   * `final` (the library save), so nothing changed between a check and the send passes for the copy Finalize wrote.
   */
  async recorded(design: string): Promise<{ readonly path: string; readonly final: string; readonly source: string } | null> {
    const abs = resolve(design);
    const rec = this.recordOf(await this.load(), abs);
    if (!rec) return null;
    if ((await hashOfDesign(abs)) !== rec.source) return null;
    return { path: finalPathOf(abs), final: rec.final, source: rec.source };
  }
}
