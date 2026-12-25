// SPDX-License-Identifier: MIT
// Which recovery companions Drydock wrote itself (Surface B Task 4 review I6, the controller's ruling): a recovery
// copy's companion may carry the texture list's unsaved images (R32), and those are written into the textures folder on
// the next save. A name proves nothing (anyone can send "Ship.recovery.SoH"), so each companion the keeper writes is
// recorded by its path and the sha256 of its text in a file in the settings folder, and only a companion whose text
// has a hash on record is trusted with them. Where it lies doesn't matter (a design's folder may be moved or renamed after
// a crash): only a text Drydock wrote on this PC is on record. No Electron here, so it is tested in Node.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';

/** The sha256 of a companion's text, hex. */
export const textHash = (text: string): string => createHash('sha256').update(text, 'utf8').digest('hex');

/** The most companions kept on record: the newest; older ones are copies long removed. */
const MAX_RECORDS = 2000;

/**
 * Recovery companions Drydock wrote, by path (resolved, without case on Windows), with their text's hash; with two, the
 * one there and the one about to replace it, while a write is under way.
 */
export class RecoveryTrust {
  private records: Record<string, string> | null = null;

  constructor(private readonly file: string, private readonly platform: NodeJS.Platform = process.platform) {}

  private key(path: string): string {
    const r = resolve(path);
    return this.platform === 'win32' ? r.toLowerCase() : r;
  }

  private load(): Record<string, string> {
    if (this.records) return this.records;
    try {
      const o = JSON.parse(readFileSync(this.file, 'utf8')) as unknown;
      this.records = o && typeof o === 'object' && !Array.isArray(o) ? Object.fromEntries(Object.entries(o as Record<string, unknown>).filter(([, v]) => typeof v === 'string')) as Record<string, string> : {};
    } catch {
      this.records = {};
    }
    return this.records;
  }

  private save(): void {
    try {
      mkdirSync(dirname(this.file), { recursive: true });
      writeFileSync(this.file, JSON.stringify(this.records ?? {}));
    } catch {
      // Not on record: the copy's unsaved images are left out when it is opened, with a note. Never a wrong file.
    }
  }

  /**
   * The keeper is about to write `text` as the companion at `path`: from now until `record`, that text and the one there
   * before are both trusted, so Drydock stopping on either side of the write leaves a copy that can be restored whole.
   * Call the answer when the write failed: a write is whole or not at all, so the text there before is there still, and
   * the record goes back to it. Without that, a second refused write would drop it, and its paint with it.
   */
  expect(path: string, text: string): () => void {
    const were = this.load()[this.key(path)];
    const before = were?.split(' ').at(-1);
    this.set(path, before === undefined ? textHash(text) : `${before} ${textHash(text)}`);
    return () => (were === undefined ? this.remove(path) : this.set(path, were));
  }

  /** The keeper wrote `text` as the companion at `path`. */
  record(path: string, text: string): void {
    this.set(path, textHash(text));
  }

  private set(path: string, hashes: string): void {
    const r = this.load();
    delete r[this.key(path)];
    r[this.key(path)] = hashes;
    const keys = Object.keys(r);
    for (const k of keys.slice(0, Math.max(0, keys.length - MAX_RECORDS))) delete r[k];
    this.save();
  }

  /** The keeper removed the companion at `path`. */
  remove(path: string): void {
    const r = this.load();
    if (!(this.key(path) in r)) return;
    delete r[this.key(path)];
    this.save();
  }

  /** Whether `text` is, to the letter, a recovery companion Drydock wrote on this PC and hasn't removed, wherever it was read. */
  trusts(text: string): boolean {
    const hash = textHash(text);
    return Object.values(this.load()).some((h) => h.split(' ').includes(hash));
  }
}
