// SPDX-License-Identifier: MIT
// The user's own notes on the guide's steps, by design: guide-notes.json in the settings folder, by the design's path.
// They stay on this PC. A design never saved has its notes in memory until its first save.
import { readFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { isGuideStep, NOTE_LIMIT, type GuideNotes, type GuideStepId } from '../shared/guide';
import { TEXT } from '../shared/text';
import { writeFileAtomic } from './file-guard';
import type { TabId } from './tabs';

export interface GuideNotesDeps {
  /** The settings folder. */
  dir: string;
  /** The design file of a tab, or null for one never saved. */
  pathOf(tab: TabId): string | null;
  platform?: NodeJS.Platform;
}

export const NOTES_FILE = 'guide-notes.json';
/** How long after the last letter a note is written, ms. */
const TYPING_MS = 500;

/** A note as typed so far, not written yet. */
interface Typed {
  step: GuideStepId;
  text: string;
  path: string | null;
  timer: NodeJS.Timeout;
  done(): void;
  fail(e: unknown): void;
}

/** The file: each design's notes by its path. What this version doesn't know is kept as it was. */
interface NotesFile {
  version: number;
  designs: Record<string, unknown>;
  [key: string]: unknown;
}

const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);

/** The notes of an entry of the file that this version can show. */
function notesOf(entry: unknown): GuideNotes {
  const out: GuideNotes = {};
  if (!isRecord(entry)) return out;
  for (const [step, text] of Object.entries(entry)) if (isGuideStep(step) && typeof text === 'string') out[step] = text.slice(0, NOTE_LIMIT);
  return out;
}

/** The system's code of an error: its message may hold a path, which the error log shouldn't. */
const codeOf = (e: unknown): string => (e as { code?: string } | null)?.code ?? 'unreadable';

export class GuideNotesStore {
  /** The notes of the designs never saved, by tab, and those of a design whose first save couldn't write them, until something can. */
  private readonly unsaved = new Map<TabId, GuideNotes>();
  /** Each tab's design file as last told (moved), for what to take along on a Save As. */
  private readonly files = new Map<TabId, string | null>();
  /** The note being typed in each tab. The page sends each letter, so none is lost however the page goes. */
  private readonly typed = new Map<TabId, Typed>();
  /** The file is read and written one call after another. */
  private tail: Promise<unknown> = Promise.resolve();

  constructor(readonly d: GuideNotesDeps) {}

  read(tab: TabId): Promise<GuideNotes> {
    this.flush(tab);
    const path = this.d.pathOf(tab);
    return this.queued(async () => {
      const held = this.unsaved.get(tab);
      if (path === null || held) return { ...held };
      const file = await this.load().catch((e: unknown) => {
        console.warn(`the guide's notes can't be read: ${codeOf(e)}`);
        throw new Error(TEXT.guidePanel.notesUnreadable);
      });
      return notesOf(file.designs[this.key(path)]);
    });
  }

  /**
   * `text` is within NOTE_LIMIT; empty takes the note out. Written once the typing rests, or sooner when anything asks
   * for the notes: a later text of the same note stands for this one. Rejects with a sentence for the user.
   */
  write(tab: TabId, step: GuideStepId, text: string): Promise<void> {
    const path = this.d.pathOf(tab);
    const was = this.typed.get(tab);
    if (was?.step === step && was.path === path) {
      clearTimeout(was.timer);
      was.done();
    } else this.flush(tab);
    return new Promise((done, fail) => this.typed.set(tab, { step, text, path, done, fail, timer: setTimeout(() => this.flush(tab), TYPING_MS) }));
  }

  /** Every note is written, or couldn't be: before the app goes. */
  async settled(): Promise<void> {
    for (const tab of [...this.typed.keys()]) this.flush(tab);
    await this.tail;
  }

  private flush(tab: TabId): void {
    const t = this.typed.get(tab);
    if (!t) return;
    this.typed.delete(tab);
    clearTimeout(t.timer);
    this.put(tab, t).then(t.done, t.fail);
  }

  private put(tab: TabId, { step, text, path }: Typed): Promise<void> {
    return this.queued(async () => {
      const held = this.unsaved.get(tab);
      if (path === null || held) {
        const notes = { ...held };
        if (text) notes[step] = text;
        else delete notes[step];
        this.unsaved.set(tab, notes);
        if (path === null) return;
      }
      await this.change((designs) => {
        const key = this.key(path);
        const had = this.unsaved.get(tab) ?? designs[key];
        const entry: Record<string, unknown> = isRecord(had) ? { ...had } : {};
        if (text) entry[step] = text;
        else delete entry[step];
        if (Object.keys(entry).length) designs[key] = entry;
        else delete designs[key];
      });
      this.unsaved.delete(tab);
    });
  }

  /**
   * The tab's design has another file now: a first save, Save As (`opened` false; the notes go along, and stay with the old
   * file too), or another design was opened in the tab (`opened` true).
   */
  moved(tab: TabId, path: string | null, opened: boolean): void {
    this.flush(tab);
    const from = this.files.get(tab) ?? null;
    this.files.set(tab, path);
    void this.queued(async () => {
      const held = this.unsaved.get(tab);
      if (opened) {
        this.unsaved.delete(tab);
        return;
      }
      if (path === null || (from !== null && this.key(from) === this.key(path))) return;
      if (from === null && !held) return;
      await this.change((designs) => {
        const key = this.key(path);
        const entry = held ?? (from === null ? undefined : designs[this.key(from)]);
        // The file saved over was another design's: its notes go with it.
        if (isRecord(entry) && Object.keys(entry).length) designs[key] = { ...entry };
        else delete designs[key];
      });
      this.unsaved.delete(tab);
    }).catch((e: unknown) => console.warn(`the guide's notes couldn't be taken along to the new file: ${codeOf(e)}`));
  }

  /** Tab `to` has the design never saved that was in tab `from`. */
  movedOver(from: TabId, to: TabId): void {
    this.flush(from);
    void this.queued(async () => {
      const held = this.unsaved.get(from);
      this.unsaved.delete(from);
      if (held) this.unsaved.set(to, held);
    });
  }

  dropTab(tab: TabId): void {
    this.flush(tab);
    this.files.delete(tab);
    void this.queued(async () => void this.unsaved.delete(tab));
  }

  private queued<T>(fn: () => Promise<T>): Promise<T> {
    const run = this.tail.then(fn);
    this.tail = run.catch(() => undefined);
    return run;
  }

  private key(path: string): string {
    const r = resolve(path);
    return (this.d.platform ?? process.platform) === 'win32' ? r.toLowerCase() : r;
  }

  private get file(): string {
    return join(this.d.dir, NOTES_FILE);
  }

  /** The file, or an empty one where there is none. Throws where it can't be read or isn't a notes file. */
  private async load(): Promise<NotesFile> {
    let text: string;
    try {
      text = await readFile(this.file, 'utf8');
    } catch (e) {
      if (codeOf(e) === 'ENOENT') return { version: 1, designs: {} };
      throw e;
    }
    const o = JSON.parse(text) as unknown;
    if (!isRecord(o) || o.version !== 1 || !isRecord(o.designs)) throw new Error('not a notes file');
    return o as unknown as NotesFile;
  }

  /** Reads the file anew, changes it and writes it. A file that can't be read is left as it is. */
  private async change(edit: (designs: Record<string, unknown>) => void): Promise<void> {
    try {
      const file = await this.load();
      edit(file.designs);
      await writeFileAtomic(this.file, Buffer.from(JSON.stringify(file, null, 1), 'utf8'));
    } catch (e) {
      console.warn(`the guide's notes couldn't be saved: ${codeOf(e)}`);
      throw new Error(TEXT.guidePanel.notesNotSaved);
    }
  }
}
