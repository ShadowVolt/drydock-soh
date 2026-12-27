// SPDX-License-Identifier: MIT
// Claude's save_design in the page: the user's own save, with the same questions. While one of them waits, Claude's call
// doesn't: after a while it is answered with what the user is asked, and the save goes on when they answer. How it ended is
// told to the next save_design of the same kind.
import type { ClaudeFileCommand } from '../shared/ipc';
import { TEXT } from '../shared/text';
import type { DocumentSession, SaveWaits } from './document';

type SaveCommand = Extract<ClaudeFileCommand, { kind: 'save' }>;
interface Told {
  ok: boolean;
  text: string;
}

/** How long a call waits for the user's answer before Claude is told of the question (ms). */
const ANSWER_MS = 20_000;

export class ClaudeSaves {
  /** The save Claude was told waits for the user, until its end is told. */
  private left: { readonly key: string; readonly run: Promise<Told>; ended: Told | null } | null = null;

  constructor(private readonly session: DocumentSession, private readonly answerMs = ANSWER_MS) {}

  async save(cmd: SaveCommand): Promise<Told> {
    const key = JSON.stringify([cmd.path ?? null, cmd.copy === true, cmd.withoutNotes === true]);
    const left = this.left;
    if (left?.ended === null) {
      const waits = this.session.waiting;
      if (left.key !== key && waits) return { ok: false, text: TEXT.claude.saveBehind(said(waits)) };
      if (left.key === key) return this.answered(key, left.run);
    }
    this.left = null;
    // One that was saved is saved again, with what changed since; a no is told once.
    if (left?.ended?.ok === false && left.key === key) return left.ended;
    return this.answered(key, this.run(cmd));
  }

  /** `run`'s end, or what it waits for once the user has had `answerMs` to answer. */
  private answered(key: string, run: Promise<Told>): Promise<Told> {
    return new Promise((done, failed) => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      let gone = false;
      const wait = (w: SaveWaits): void => {
        clearTimeout(timer);
        timer = setTimeout(() => {
          off();
          gone = true;
          const left = { key, run, ended: null as Told | null };
          this.left = left;
          run.then((r) => (left.ended = r), (e: unknown) => (left.ended = { ok: false, text: TEXT.claude.saveFailed(e instanceof Error ? e.message : String(e)) }));
          done({ ok: false, text: TEXT.claude.saveWaiting(said(w)) });
        }, this.answerMs);
      };
      const off = this.session.onWaiting((w, yes) => (yes === null ? wait(w) : clearTimeout(timer)));
      if (this.session.waiting) wait(this.session.waiting);
      const over = (): void => {
        clearTimeout(timer);
        off();
        // Told here, so no later call hears it again.
        if (!gone && this.left?.run === run) this.left = null;
      };
      run.then((r) => (over(), done(r)), (e: unknown) => (over(), failed(e)));
    });
  }

  private async run(cmd: SaveCommand): Promise<Told> {
    const { session } = this;
    const lines: string[] = [];
    let no: string | null = null;
    const offs = [
      session.onMessage((m) => void lines.push(m)),
      session.onWaiting((w, yes) => {
        if (yes === false) no = w.no;
      }),
    ];
    try {
      const bare = cmd.withoutNotes === true;
      const ok = await (cmd.copy ? session.saveCopy(cmd.path, bare) : cmd.path === undefined ? session.save(bare) : session.saveTo(cmd.path, bare));
      // The ship is on disk, and what was said tells what isn't.
      if (session.savedWithoutNotes) return { ok: true, text: lines.join(' ') };
      if (!ok) return { ok, text: no ?? TEXT.claude.saveFailed(lines.length ? lines.join(' ') : TEXT.claude.saveNoReason) };
      const own = session.path;
      const text = cmd.copy && cmd.path !== undefined && cmd.path !== own ? TEXT.claude.copied(cmd.path, own) : TEXT.claude.saved(own ?? '');
      return { ok, text: [text, ...lines].join(' ') };
    } finally {
      for (const off of offs) off();
    }
  }
}

const said = (w: SaveWaits): string => (w.question === null ? TEXT.claude.waitsDialog : TEXT.claude.waitsQuestion(w.question, w.buttons));
