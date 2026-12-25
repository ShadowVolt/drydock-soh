// SPDX-License-Identifier: MIT
// The error log: the faults of main, the pages, the workers and the core, one JSON line each with its time, in
// logs/errors.log of the settings folder. It stays on this PC and nothing sends it anywhere. It is limited in size:
// past the limit the oldest lines go first. The user's folder is written as ~ (redact.ts).
import * as nodeFs from 'node:fs';
import { join } from 'node:path';
import { homeAsTilde, type Person } from './redact';

export type FaultSource = 'main' | 'page' | 'worker' | 'core' | 'graphics';

export interface Fault {
  t: string;
  src: FaultSource;
  msg: string;
}

export const LOG_LIMIT_BYTES = 256 * 1024;
/** What is left after a trim, so that not every line past the limit rewrites the file. */
const LOG_KEEP_BYTES = 192 * 1024;
export const ENTRY_LIMIT_CHARS = 4000;

export type LogFs = Pick<typeof nodeFs, 'appendFileSync' | 'mkdirSync' | 'readFileSync' | 'statSync' | 'writeFileSync'>;

export class ErrorLog {
  readonly file: string;
  private last = '';

  constructor(
    readonly dir: string,
    private readonly person: Person,
    private readonly now: () => Date = () => new Date(),
    private readonly fs: LogFs = nodeFs,
  ) {
    this.file = join(dir, 'errors.log');
  }

  /** Adds a fault. The same one again right after is left out, so a fault in a loop can't push the others away. Never throws. */
  add(src: FaultSource, msg: string): void {
    const clean = homeAsTilde(msg, this.person).slice(0, ENTRY_LIMIT_CHARS);
    const key = `${src}\n${clean}`;
    if (key === this.last) return;
    this.last = key;
    try {
      this.fs.mkdirSync(this.dir, { recursive: true });
      this.fs.appendFileSync(this.file, `${JSON.stringify({ t: this.now().toISOString(), src, msg: clean } satisfies Fault)}\n`);
      if (this.fs.statSync(this.file).size > LOG_LIMIT_BYTES) this.trim();
    } catch {
      // A log that can't be written must not make a fault of its own.
    }
  }

  private trim(): void {
    const lines = this.fs.readFileSync(this.file, 'utf8').split('\n').filter((l) => l !== '');
    const kept: string[] = [];
    let size = 0;
    for (let i = lines.length - 1; i >= 0; i--) {
      size += Buffer.byteLength(lines[i]!) + 1;
      if (size > LOG_KEEP_BYTES) break;
      kept.unshift(lines[i]!);
    }
    this.fs.writeFileSync(this.file, kept.map((l) => `${l}\n`).join(''));
  }

  /** The newest `n` faults, oldest first; a line that can't be read is left out. */
  newest(n: number): Fault[] {
    let text: string;
    try {
      text = this.fs.readFileSync(this.file, 'utf8');
    } catch {
      return [];
    }
    const out: Fault[] = [];
    for (const line of text.split('\n')) {
      try {
        const f = JSON.parse(line) as Partial<Fault>;
        if (typeof f.t === 'string' && typeof f.src === 'string' && typeof f.msg === 'string') out.push(f as Fault);
      } catch {
        // A half-written line.
      }
    }
    return out.slice(-n);
  }
}
