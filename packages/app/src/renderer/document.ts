// SPDX-License-Identifier: MIT
// The window's open design: the session that opens, saves and tracks whether it has unsaved changes. The design
// itself lives in the document worker; the session works on a DocumentHost, the page's view of it (worker-host.ts).
// Clean and dirty go by the worker's marks: the state the page shows is clean when its mark is the mark of the last
// state saved (DocumentHost.saved, which the worker's word alone moves), so an undo back to it is clean though the page
// holds a new object.
import { NOTES_UNREAD } from '../shared/notes-unread';
import * as api from '@drydock-soh/core/api';
import { notesHeld, op, type FacesApart } from '@drydock-soh/core-rs';
import type { CompanionSave, DiskEvent, DrydockBridge, LostNotes, OpenResult, Question, RecoveredPlace, WriteResult } from '../shared/ipc';
import type { SaveWritten } from '../shared/doc-protocol';
import { TEXT } from '../shared/text';
import { fontsOf } from '../shared/design-bytes';
import { OutsideEdits, type OutsideAnswer, type OutsideEdit } from './outside-edits';
import type { MessageKind, StatusFn } from './status-message';
import { onTyped, takeTyped, typedNow } from './typed-field';
import type { DocumentHost, WindowDoc } from './worker-host';

export type { ChecksState, DocumentHost, SaveData } from './worker-host';
export type { OutsideAnswer, OutsideEdit } from './outside-edits';

/** Whether somebody gave the ship this name: a new design starts as Untitled. */
const named = (name: string): boolean => name !== '' && name !== TEXT.document.untitled;

/** The bytes of a new, empty spacecraft design called `name`. */
export function newDesignBytes(name: string): Uint8Array {
  return api.saveDesign(api.newDesign('spacecraft', name));
}

const baseName = (path: string): string => {
  const file = path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
  const dot = file.lastIndexOf('.');
  return dot > 0 ? file.slice(0, dot) : file;
};

// The buttons of TEXT.replaceAsk, in the order Question.buttons lists them.
const SAVE = 0;
const DONT_SAVE = 1;
const CANCEL = 2;
// The buttons of TEXT.recovery.ask.
const RESTORE = 0;
const OPEN_SAVED = 1;
/** The answers when a copy's companion couldn't be read. */
const TRY_AGAIN = 0;
const RESTORE_WITHOUT = 1;
/** Of TEXT.companion.lostAsk. */
const PUT_BACK = 0;

type LoadResult = OpenResult | { ok: true; path: null; bytes: Uint8Array; companionText: null; companionUnread?: undefined; companionInside?: undefined; lostNotes?: undefined };

/** The most tiles of unsaved paint the page packs for a recovery copy itself, about a tenth of a second's worth. */
const PAGE_PACKS = 64;

/** The open design as a save begins with it (DocumentHost.saveBegin): its bytes, the mark of their state, the save's number, and what main writes beside them. */
/** The answers to a write that `give` goes on from. */
type Unfinished = { needLayers: string[] } | { needAnew: true } | { noNotes: string };

interface Captured {
  host: DocumentHost;
  bytes: Uint8Array;
  mark: string;
  save: number;
  companion: CompanionSave;
  /** Why the worker gave nothing for this save: the bytes are of the page's own copy, and there is no text. */
  lost?: string;
}

/** Calls each of `fns`; one that throws (the page's core may be stopped) is logged, and keeps neither the rest nor a save from going on. */
function tellEach(fns: Iterable<() => void>): void {
  for (const fn of [...fns]) {
    try {
      fn();
    } catch (err) {
      console.error('a listener of the document session failed', err);
    }
  }
}

/** What a save waits for: a question with its buttons, or (`question` null) the save dialog. */
export interface SaveWaits {
  readonly question: string | null;
  readonly buttons: readonly string[];
  /** What Claude is told when the user says no. */
  readonly no: string;
}

export class DocumentSession {
  private current: DocumentHost;
  private filePath: string | null = null;
  private stopped = false;
  /** The companion text the open design's worker was last given or gave, for opening it again after the worker is lost. */
  private companionNow: string | null = null;
  /**
   * What was said of the open design's companion when it couldn't be read, or its text couldn't be used; null when it
   * could. While it is set, no text the page has is that file's: a new worker is told so, and a recovery copy says it.
   */
  private unreadNow: readonly string[] | null = null;
  /** Whether the companion text the design was opened with was trusted with unsaved images (a recorded recovery copy, review I6). */
  private trustNow = false;
  /** The joined faces that another program's changes left none of, until the line saying so is answered or closed. */
  private apartNow: readonly FacesApart[] = [];
  /** What Claude is told of the open design's notes: lost, put back, or from outside its file. Null when they were in it. */
  private notesTold: string | null = null;
  private diskState: 'changed' | 'deleted' | null = null;
  private fileName: string;
  private unsubHost: () => void;
  /** A painted design is being saved (TEXT.save.saving): its sheets are drawn and its layers written. */
  private savingNow = false;
  /**
   * A save that changes the files is with main, or the worker hasn't yet said what it makes of the design: which state the
   * disk holds isn't known, so every state counts as unsaved, the one saved before too.
   */
  private settling = false;
  /**
   * What a save wrote for a design whose worker hasn't taken it in: a worker lost first is told of it on the next. In
   * another folder (`moved`), the layer files that worker knew are the old folder's.
   */
  private untaken: { host: DocumentHost; written: SaveWritten } | null = null;
  /** The texture files other programs save while the design is open. */
  private readonly outside: OutsideEdits;
  /** What the commits of saves had to say, until a save that worked says it. */
  private sheetNotes: string[] = [];
  /** The textures said to keep their last sheet, as their layers can't be committed: each once for the design opened. */
  private readonly toldSheets = new Set<string>();
  private readonly stateFns = new Set<() => void>();
  private readonly messageFns = new Set<StatusFn>();
  private readonly viewBackFns = new Set<() => void>();
  private readonly unsubDisk: () => void;
  private readonly unsubLost: () => void;
  // Every operation that can replace the design or write it runs one after another through this chain, so none
  // overlaps another: a save can't land on a design opened after it started, and a question always sees the
  // state the previous operation left.
  private tail: Promise<unknown> = Promise.resolve();

  /** Whether the open design's companion file is there but couldn't be read: what it held is lost to this window. */
  get companionLost(): boolean {
    return this.unreadNow !== null;
  }

  /** One line for Claude on what became of the design's notes as it was opened; null when they came out of its own file. */
  get notesLine(): string | null {
    return this.notesTold;
  }

  /** The joined faces the open design lost to another program's changes, by part; empty when none, or once dismissed. */
  get facesApart(): readonly FacesApart[] {
    return this.apartNow;
  }

  /** The line about the faces that came apart is closed, or its Join Flat Faces has run. */
  dismissFacesApart(): void {
    if (!this.apartNow.length) return;
    this.apartNow = [];
    this.notify();
  }

  /** Opens a new, empty design in the window's worker first, and starts the session on it. */
  static async start(bridge: DrydockBridge, doc: WindowDoc): Promise<DocumentSession> {
    const { host } = await doc.open(newDesignBytes(TEXT.document.untitled), null);
    return new DocumentSession(bridge, doc, host);
  }

  private constructor(
    private readonly bridge: DrydockBridge,
    private readonly doc: WindowDoc,
    host: DocumentHost,
  ) {
    this.current = host;
    this.fileName = host.design.name ?? TEXT.document.untitled;
    this.unsubHost = this.bindHost(host);
    this.outside = new OutsideEdits({
      bridge, host: () => this.current, queued: (fn) => this.queued(fn), say: (text, kind) => this.say(text, kind),
      unsaved: () => {
        if (this.current.saved === null) return;
        this.current.saved = null;
        this.notify();
      },
    });
    this.outside.opened();
    this.unsubDisk = bridge.onDisk((e: DiskEvent) => {
      this.diskState = e.kind;
      this.notify();
    });
    const offLost = doc.onLost((reason) => this.workerLost(reason));
    const offView = doc.onViewLost((stays) => {
      if (stays) {
        this.stopped = true;
        return this.say(TEXT.document.viewKeepsStopping, 'problem');
      }
      tellEach(this.viewBackFns);
      this.say(TEXT.document.viewRestarted, 'warning');
    });
    const offTyped = onTyped(() => this.notify());
    this.unsubLost = () => (offLost(), offView(), offTyped());
    this.notify();
  }

  get host(): DocumentHost {
    return this.current;
  }
  get path(): string | null {
    return this.filePath;
  }
  get name(): string {
    return this.fileName;
  }
  get dirty(): boolean {
    return this.settling || this.current.mark !== this.current.saved || typedNow();
  }
  /** True while a design with paint layers is being saved, which can take seconds: the status bar says so. */
  get saving(): boolean {
    return this.savingNow;
  }
  /** True once the page's core failed too often and was left stopped, for as long as the page is there. */
  get viewStopped(): boolean {
    return this.stopped;
  }
  get disk(): 'changed' | 'deleted' | null {
    return this.diskState;
  }

  /** Starts a new, empty design called `name` (Untitled when left out). False when the user cancelled or a save they asked for failed. */
  newDesign(name?: string): Promise<boolean> {
    return this.queued(() =>
      this.replace(false, () => ({ ok: true, path: null, bytes: newDesignBytes(name ?? TEXT.document.untitled), companionText: null })),
    );
  }

  /** Shows the open dialog. False when nothing was opened here (cancelled, opened in another tab, or a failure that was reported). */
  open(): Promise<boolean> {
    // Asked again after a Save in the question: the file picked, not the dialog a second time.
    return this.queued(() => this.openFrom(() => this.bridge.openDialog(), (path) => this.bridge.openPath(path)));
  }

  /** `byClaude`: open_design asked for it, and the question before the open design goes says so. */
  openPath(p: string, byClaude = false): Promise<boolean> {
    return this.queued(async () => {
      this.byClaude = byClaude;
      try {
        return await this.openFrom(() => this.bridge.openPath(p), () => this.bridge.openPath(p));
      } finally {
        this.byClaude = false;
      }
    });
  }

  /** Opens one of the recovered copies (a design never saved) as a new unsaved design: the project's, or `place` 'settings'. */
  openRecovered(name: string, place: RecoveredPlace = 'project'): Promise<boolean> {
    return this.queued(() => this.openFrom(() => this.bridge.openRecovered(name, place), () => this.bridge.openRecovered(name, place)));
  }

  /** Adopts what bridge.initialFile() returned. No question: the window has nothing to lose yet. */
  openInitial(r: OpenResult): Promise<boolean> {
    return this.queued(async () => this.takeResult(r));
  }

  /**
   * True once all of the design is on disk; false when the user cancelled, it failed, or something of it couldn't be written (said). So with saveAs and saveTo.
   * `withoutNotes` is Claude's answer, in place of the user's, to the question whether to save a ship whose notes can't be had.
   */
  save(withoutNotes?: boolean): Promise<boolean> {
    return this.queued(() => this.answeredWith(withoutNotes, () => this.firstSave(() => this.doSave())));
  }

  saveAs(): Promise<boolean> {
    return this.queued(() => this.firstSave(() => this.doSaveAs()));
  }

  /** Saves to `path`, which becomes the design's file; a file there that isn't this design's as opened is asked about first. */
  saveTo(path: string, withoutNotes?: boolean): Promise<boolean> {
    return this.queued(() => this.answeredWith(withoutNotes, () => this.firstSave(() => this.doSaveTo(path))));
  }

  /** Saves a copy where the user picks, or at `path`: the design keeps the file it has, and stays unsaved where it was. */
  saveCopy(path?: string, withoutNotes?: boolean): Promise<boolean> {
    return this.queued(() => this.answeredWith(withoutNotes, async () => {
      this.copying = true;
      try {
        return await (path === undefined ? this.doSaveAs() : this.doSaveTo(path));
      } finally {
        this.copying = false;
      }
    }));
  }
  /** The save running is of a copy. */
  private copying = false;

  /** What a save waits for the user to answer, or null; told to onWaiting as it comes, and again with whether the user said yes. */
  waiting: SaveWaits | null = null;
  private readonly waitingFns = new Set<(w: SaveWaits, yes: boolean | null) => void>();
  onWaiting(fn: (w: SaveWaits, yes: boolean | null) => void): () => void {
    this.waitingFns.add(fn);
    return () => void this.waitingFns.delete(fn);
  }

  /** Runs `ask`, which waits for the user, with `waiting` set; `yes` is whether the answer lets the save go on. */
  private async waitFor<T>(w: SaveWaits, ask: () => Promise<T>, yes: (r: T) => boolean): Promise<T> {
    this.waiting = w;
    for (const fn of [...this.waitingFns]) fn(w, null);
    let r: T;
    try {
      r = await ask();
    } finally {
      this.waiting = null;
    }
    for (const fn of [...this.waitingFns]) fn(w, yes(r));
    return r;
  }

  /** Whether Claude's save may go over the file at `path`: the box says who asks, what for and which file, and No is where Enter is. */
  private async claudeMayReplace(path: string, other: boolean): Promise<boolean> {
    const file = path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
    const T = TEXT.claude;
    const q: Question = {
      title: T.asks, message: T.wantsReplace(file), detail: (other ? T.replaceOther : T.replaceChanged)(this.fileName),
      buttons: [T.replace, T.dontReplace], cancelId: 1, defaultId: 1,
    };
    return (await this.waitFor({ question: q.message, buttons: q.buttons, no: T.notReplaced(path) }, () => this.bridge.ask(q), (n) => n === 0)) === 0;
  }
  /** The operation running is Claude's: what it asks says so. */
  private byClaude = false;

  /** The last save wrote the ship without its notes. */
  get savedWithoutNotes(): boolean {
    return this.bareSaved;
  }
  private bareSaved = false;
  /** Whether to save without notes that can't be had; undefined: the user is asked. */
  private bareAnswer: boolean | undefined = undefined;

  private async answeredWith(answer: boolean | undefined, run: () => Promise<boolean>): Promise<boolean> {
    this.bareAnswer = answer;
    // Only Claude's saves come with one.
    this.byClaude = answer !== undefined;
    this.bareSaved = false;
    try {
      return await run();
    } finally {
      this.bareAnswer = undefined;
      this.byClaude = false;
    }
  }

  /** Reads the file again, after the question if there are unsaved changes. */
  reload(): Promise<boolean> {
    return this.queued(async () => {
      if (this.filePath === null) {
        this.say(TEXT.files.noFile, 'problem');
        return false;
      }
      return this.replace(true, () => this.bridge.reread());
    });
  }

  /** The banner's "Keep mine": the file is left as it is and the banner goes. */
  keepMine(): Promise<void> {
    return this.queued(async () => {
      this.diskState = null;
      this.notify();
    });
  }

  /** The texture files another program changed that wait for the user: nothing of them is loaded, and nothing waits for the answer. */
  outsideEdits(): readonly OutsideEdit[] {
    return this.outside.list;
  }
  onOutsideEdits(fn: () => void): () => void {
    return this.outside.onChange(fn);
  }
  /** 'use' loads the file as one undo step, 'resample' one of another size than its layer, 'keep' leaves the design as it is. Null, or what went wrong in words. */
  answerOutsideEdit(e: OutsideEdit, answer: OutsideAnswer): Promise<string | null> {
    return this.outside.answer(e, answer);
  }

  onState(fn: () => void): () => void {
    this.stateFns.add(fn);
    return () => void this.stateFns.delete(fn);
  }
  /** Messages for the status bar, each with its kind (status-message.ts): a failed open or save is a problem. */
  onMessage(fn: StatusFn): () => void {
    this.messageFns.add(fn);
    return () => void this.messageFns.delete(fn);
  }

  /**
   * Calls `fn` after the page's own core failed, a new one was started and the design is shown again: whatever else was read
   * from the core before is dead, and who listened as it failed may not have heard.
   */
  onViewBack(fn: () => void): () => void {
    this.viewBackFns.add(fn);
    return () => void this.viewBackFns.delete(fn);
  }

  dispose(): void {
    this.unsubDisk();
    this.outside.dispose();
    this.unsubLost();
    this.unsubHost();
    this.current.dispose();
    this.doc.dispose();
  }

  private queued<T>(fn: () => Promise<T>): Promise<T> {
    const run = this.tail.then(fn);
    this.tail = run.catch(() => undefined);
    return run;
  }

  /** The name for the save dialog: a ship named since it was made goes by that, a file or a recovered copy by its own. */
  private get suggestedName(): string {
    const ship = this.current.design.name ?? '';
    return this.filePath === null && !this.recoveredCopy && named(ship) ? ship : this.fileName;
  }
  /** The open design came from a recovery copy and has no file yet: `fileName` is the lost file's. */
  private recoveredCopy = false;

  /** The design whose ship lost its name to an undo or a redo; null for none. */
  private nameUndone: DocumentHost | null = null;

  /**
   * A save by `run`. After a design's first save, or one that follows an undo of the ship's name, a ship with no name is
   * named after its file, as one undo step, and the file is written again with the name in it.
   */
  private async firstSave(run: () => Promise<boolean>): Promise<boolean> {
    const first = this.filePath === null, host = this.current;
    const ok = await run();
    const path = this.filePath;
    if (!(first || this.nameUndone === host) || !ok || path === null || host !== this.current || named(host.design.name ?? '')) return ok;
    // Edited while it was being written: those edits are the user's to save.
    const edited = this.dirty;
    const name = op('ship.nameFrom', { name: this.fileName });
    if (!named(name)) return ok;
    try {
      await host.edit(TEXT.shipPage.label.nameFromFile, api.handEdits([api.setDesignProperties({ name })], host.companion));
    } catch (err) {
      // The file is saved all the same.
      this.say(err instanceof Error ? err.message : String(err), 'problem');
      return ok;
    }
    this.say(TEXT.shipPage.namedFromFile(name), 'note');
    return host === this.current && !edited ? this.doSaveTo(path) : ok;
  }

  private async doSave(): Promise<boolean> {
    takeTyped();
    if (this.filePath === null) return this.doSaveAs();
    return this.doSaveTo(this.filePath);
  }

  /** Runs a save, `saving` while it does for a design with paint layers. */
  private async whileSaving(run: () => Promise<boolean>): Promise<boolean> {
    if (this.savingNow || !this.current.companion.surface?.stacks) return run();
    this.savingNow = true;
    this.notify();
    try {
      return await run();
    } finally {
      this.savingNow = false;
      this.notify();
    }
  }

  /**
   * Captures the design and gives it to main with `send`. When main needs the pictures of layers whose files are gone, or
   * can't be copied to the new folder, the design is captured again with them and written where main said. So it is where the
   * design's companion couldn't be read and the place chosen has none: with a companion of the session's own. Where the notes
   * can't be had at all, the ship is written without them if the user says so.
   */
  private async give(send: (c: Captured) => Promise<WriteResult>, overwrite: boolean): Promise<{ c: Captured; r: Exclude<WriteResult, Unfinished> }> {
    let c: Captured | null = null;
    let written = false, anew = false;
    const begin = async (include?: readonly string[]): Promise<Captured> => {
      const next = (c = await this.capture(include, anew));
      this.settle(next.mark !== next.host.saved);
      return next;
    };
    try {
      const first = await begin().catch((e: unknown) => (c = this.captureHere(e)));
      let r = first.lost === undefined ? await send(first) : await this.withoutNotes(first, first.lost, send);
      if ('needAnew' in r) {
        c!.host.saveDrop(c!.save);
        anew = true;
        const { bytes, companion } = await begin();
        r = await this.bridge.write(r.path, bytes, overwrite, companion);
      }
      if ('needLayers' in r) {
        c!.host.saveDrop(c!.save);
        const { bytes, companion } = await begin(r.needLayers);
        r = await this.bridge.write(r.path, bytes, overwrite, { ...companion, complete: true });
        if ('needLayers' in r) r = { ok: false, cancelled: false, message: TEXT.surface.paint.layerGone(r.needLayers.join(', ')) };
      }
      if ('noNotes' in r) {
        const { path } = r;
        r = await this.withoutNotes(c!, r.noNotes, (x) => this.bridge.write(path, x.bytes, overwrite, x.companion));
      }
      if ('needAnew' in r) r = { ok: false, cancelled: false, message: TEXT.save.failed(r.path, TEXT.save.companionNotGiven) };
      // Not asked of a ship sent without its notes.
      if ('noNotes' in r || 'needLayers' in r) r = { ok: false, cancelled: false, message: TEXT.save.failed(r.path, TEXT.save.companionNotGiven) };
      written = r.ok;
      return { c: c!, r };
    } finally {
      // What was written is settled in `saved`, which ends the save too.
      if (!written) {
        this.settle(false);
        (c as Captured | null)?.host.saveDrop((c as Captured | null)!.save);
      }
    }
  }

  /** The design as the page has it, for a save the worker gives nothing for (`e`): what is shown, with the sheets and the stored volume as they are. Throws `e` when the page can't make the file either. */
  private captureHere(e: unknown): Captured {
    const host = this.current;
    let bytes: Uint8Array;
    try {
      bytes = api.saveDesign(host.design);
    } catch {
      throw e;
    }
    return { host, bytes, mark: host.mark, save: 0, companion: { text: null, overExisting: '', unreadable: this.unreadNow !== null, ...(this.copying ? { copy: true } : {}), ...(this.byClaude ? { byClaude: true } : {}) }, lost: e instanceof Error ? e.message : String(e) };
  }

  /** Asks whether to write `c`'s ship without the notes that couldn't be had, and on a yes sends it so. Claude is told instead, and says it with an argument. */
  private async withoutNotes(c: Captured, reason: string, send: (c: Captured) => Promise<WriteResult>): Promise<WriteResult> {
    const why = reason.replace(/\.$/, '');
    if (this.bareAnswer === false) return { ok: false, cancelled: false, message: TEXT.companion.withoutForClaude(this.fileName, why) };
    if (this.bareAnswer === undefined) {
      const answer = await this.bridge.ask({ message: TEXT.companion.withoutAsk(this.fileName, why), buttons: [TEXT.companion.saveWithout, TEXT.buttons.cancel], cancelId: 1 });
      if (answer !== 0) return { ok: false, cancelled: true };
    }
    return send({ ...c, companion: { ...c.companion, withoutNotes: true } });
  }

  /** Sets `settling`, and says so where that changes whether the design counts as unsaved. */
  private settle(on: boolean): void {
    const was = this.dirty;
    this.settling = on;
    if (this.dirty !== was) this.notify();
    if (!on) this.outside.designChanged();
  }

  private doSaveTo(path: string): Promise<boolean> {
    return this.whileSaving(() => this.writeTo(path));
  }

  private async writeTo(path: string): Promise<boolean> {
    await this.lookOutside();
    const { c, r } = await this.give((x) => this.bridge.write(path, x.bytes, false, x.companion), false);
    if (r.ok) return this.saved(c, r.path, r);
    if ('changedOnDisk' in r) {
      const answer = this.byClaude ? ((await this.claudeMayReplace(path, r.other === true)) ? 0 : 2) : await this.bridge.ask({
        message: TEXT.overwriteAsk(this.fileName),
        buttons: [TEXT.overwriteButtons.saveOver, TEXT.overwriteButtons.saveAs, TEXT.buttons.cancel],
        cancelId: 2,
      });
      if (answer === 1) return this.doSaveAs();
      if (answer !== 0) return false;
      // The design may have moved on while the question was open; write what is there now.
      const again = await this.give((x) => this.bridge.write(path, x.bytes, true, x.companion), true);
      if (again.r.ok) return this.saved(again.c, again.r.path, again.r);
      return this.failed(again.r);
    }
    return this.failed(r);
  }

  /** Takes in what other programs saved into the layers' and source files unheard, before a save. Whatever goes wrong with that, the save goes on: it checks each file itself. */
  private async lookOutside(): Promise<void> {
    try {
      await this.outside.look();
    } catch (err) {
      console.warn('the texture files could not be looked at before the save', err);
    }
  }

  private doSaveAs(): Promise<boolean> {
    takeTyped();
    return this.whileSaving(async () => {
      await this.lookOutside();
      const name = this.copying ? TEXT.files.copyName(this.suggestedName) : this.suggestedName;
      const dialog = (x: Captured): Promise<WriteResult> =>
        this.waitFor({ question: null, buttons: [], no: TEXT.claude.saveDialogClosed }, () => this.bridge.saveAsDialog(name, x.bytes, x.companion), (w) => w.ok || !('cancelled' in w && w.cancelled));
      const { c, r } = await this.give(dialog, true);
      if (r.ok) return this.saved(c, r.path, r);
      return this.failed(r);
    });
  }

  /**
   * The bytes and the mark of the state they are of, from the one answer to saveBegin, so an edit (the user's or Claude's) that
   * lands during the write can't be counted as saved. The worker settles two things into the state shown first, as part
   * of it and with no undo step (redo kept): the sheets, committed from their layers, then the hull volume measured now,
   * into the stored figure (Systems S1). The bytes and mark are of that settled state, so the design counts as saved. The
   * paint layers the disk doesn't hold come along, with those `include` names. `anew`: DocumentHost.saveBegin.
   */
  private async capture(include: readonly string[] = [], anew = false): Promise<Captured> {
    const host = this.current;
    const { save, bytes, mark, companion: texts, unreadable, libraryRefs, sourceNames, unsaved, layers, layerNames, sheets } = await host.saveBegin(include, anew);
    if (sheets) {
      this.sheetNotes.push(...sheets.notes);
      for (const u of sheets.uncommitted) {
        if (this.toldSheets.has(u.texture)) continue;
        this.toldSheets.add(u.texture);
        this.sheetNotes.push(TEXT.surface.paint.lastSheet(u.name, u.why));
      }
    }
    if (host === this.current && !unreadable) this.companionNow = texts.companionText;
    // The texture list's images not on disk yet (Surface B) go along: main writes them before the companion.
    const fresh = Object.keys(unsaved).length ? { unsaved: { ...unsaved } } : {};
    const paint = layers.length ? { layers: layers.map(({ file, sha256, png }) => ({ file, sha256, ...(png ? { png } : {}) })), layerNames: [...layerNames] } : {};
    const open = this.outside.unsettled();
    return {
      host, bytes, mark, save,
      companion: {
        save, ...(open.length ? { unsettled: open } : {}), text: texts.companionText, overExisting: texts.companionTextOverExisting, unreadable,
        libraryRefs: [...libraryRefs], sourceNames: [...sourceNames], ...fresh, ...paint, ...(anew ? { anew } : {}), ...(this.copying ? { copy: true } : {}), ...(this.byClaude ? { byClaude: true } : {}),
        ...(unreadable && api.writeCompanion(host.companion) !== api.writeCompanion(api.EMPTY_COMPANION) ? { unkept: true } : {}),
      },
    };
  }

  /**
   * A write finished for `host`'s design; it only counts if that host is still the open one. False when something of the
   * design couldn't be written (said in the notes): it stays unsaved, and whoever asked for the save hears that it isn't.
   */
  private async saved({ host, mark, save, companion }: Captured, path: string, r: Extract<WriteResult, { ok: true }>): Promise<boolean> {
    // What the write said about the companion file is the user's to hear, whichever design is open now.
    for (const note of [...this.sheetNotes.splice(0), ...r.notes]) this.say(note, r.withoutNotes ? 'warning' : 'note');
    const whole = r.leftUnsaved !== true;
    if (r.withoutNotes) {
      // The design took nothing of this save: its names and hashes, its file and what is unsaved are as before.
      this.bareSaved = true;
      this.settle(false);
      host.saveDrop(save);
      if (!this.copying) host.saved = null;
      if (host === this.current && path === this.filePath) this.diskState = null;
      this.notify();
      return false;
    }
    if (host !== this.current || r.copied) {
      this.settle(false);
      host.saveDrop(save);
      return whole;
    }
    this.filePath = path;
    this.fileName = baseName(path);
    this.diskState = null;
    // The design has a companion of its own from here on, also for a worker started again.
    if (companion.anew === true && !companion.unreadable) this.unreadNow = null;
    // Main hears of a saved design only at the end, as it lets the recovery copy go then.
    host.saved = mark;
    this.settling = true;
    // The names and hashes that are in the files, in the companion main wrote too, go into every state of the history at
    // once, also when the state shown, after an undo meanwhile, names none of them. An unsaved image goes only where a
    // state holds the very bytes that were written.
    const written: SaveWritten = {
      save, moved: r.moved === true, renamed: r.renamed ?? {}, written: r.written ?? {}, layers: r.layers ?? {}, sources: r.sources ?? {}, libraryPaths: r.libraryPaths ?? {},
    };
    this.untaken = { host, written };
    let taken = false;
    try {
      taken = await this.partOfSave(() => host.saveDone(written, path, !whole));
      if (taken) this.untaken = null;
      else host.saveDrop(save);
    } finally {
      this.settling = false;
    }
    // Also when the worker is lost, or refused it: the design doesn't have the names and hashes that are in the files.
    if (!whole || !taken) host.saved = null;
    if (host === this.current) this.outside.saved(r.layers ?? {}, r.outside ?? [], r.moved === true);
    this.notify();
    return whole;
  }

  /**
   * A change the save itself makes to the open design, in every state of its undo history and with no step. The state saved
   * stays the saved one, by what the worker says it became (DocumentHost.saved), whatever the page shows meanwhile. A
   * refusal is said, and answered with false.
   */
  private async partOfSave(change: () => Promise<unknown>): Promise<boolean> {
    try {
      await change();
      return true;
    } catch (err) {
      this.say(err instanceof Error ? err.message : String(err), 'problem');
      return false;
    }
  }

  private failed(r: Exclude<WriteResult, { ok: true } | Unfinished>): boolean {
    if ('message' in r && r.message) this.say(r.message, 'problem');
    return false;
  }

  /**
   * An open asks main first: main decides where the design goes (tab-rules.ts). Only a read for this tab comes back ok,
   * and only then is the design replaced, after the question when it has unsaved changes. A design main opened in
   * another tab, or a tab it showed, is no failure and says nothing.
   */
  private async openFrom(ask: () => Promise<OpenResult>, again: (path: string) => Promise<OpenResult>): Promise<boolean> {
    const r = await ask();
    if (!r.ok) return r.cancelled ? false : this.takeResult(r);
    // A Save in the question may write the very file read (a tab opening its own file again): the read made before it
    // is answered as not taken, and main is asked `again`, so the design and main's baseline are the file as saved.
    return this.replace(true, () => again(r.path), r);
  }

  /**
   * Loads something that will replace the open design. Unsaved changes are asked about first; the design can change
   * during the question, the save it starts and the load, so the question is asked again until the design that
   * gets replaced is one the user has answered for. `read` is a read main already made for it (an open asks main
   * first), answered as refused when it isn't taken.
   */
  private async replace(rereadAfterSave: boolean, load: () => Promise<LoadResult> | LoadResult, read: LoadResult | null = null): Promise<boolean> {
    let answeredFor: string | null = null;
    let loaded: LoadResult | null = read;
    // A file main read and that isn't taken in the end (Cancel, a failed save, a reread after a save) is answered as
    // refused, so main stays on the old file.
    try {
      for (;;) {
        if (this.dirty && this.current.mark !== answeredFor) {
          const T = TEXT.claude;
          const answer = await this.bridge.ask(this.byClaude && read?.ok && read.path !== null
            ? { title: T.asks, message: T.wantsOpen(read.path.slice(Math.max(read.path.lastIndexOf('/'), read.path.lastIndexOf('\\')) + 1)), detail: T.openUnsaved(this.fileName), buttons: [T.saveAndOpen, T.openUnsavedAnyway, T.dontOpen], cancelId: CANCEL, defaultId: CANCEL }
            : {
            message: TEXT.replaceAsk(this.fileName),
            buttons: [TEXT.buttons.save, TEXT.buttons.dontSave, TEXT.buttons.cancel],
            cancelId: CANCEL,
          });
          if (answer === DONT_SAVE) {
            answeredFor = this.current.mark;
          } else if (answer === SAVE) {
            if (!(await this.firstSave(() => this.doSave()))) return false;
            if (rereadAfterSave) {
              this.answerMain(loaded, false);
              loaded = null;
            }
          } else {
            return false;
          }
          continue;
        }
        if (loaded === null) {
          loaded = await load();
          if (!loaded.ok) return await this.takeResult(loaded);
          continue; // the design may have changed while it loaded
        }
        const r = loaded;
        loaded = null; // takeResult answers main itself
        return await this.takeResult(r);
      }
    } finally {
      this.answerMain(loaded, false);
    }
  }

  /** Tells main whether the page took a file main read for it (not a new design, which main never read). */
  private answerMain(r: LoadResult | null, accepted: boolean): void {
    if (r?.ok && r.path !== null) this.bridge.opened(r.token, accepted);
  }

  private async takeResult(r: LoadResult): Promise<boolean> {
    if (!r.ok) {
      if (!r.cancelled) this.say(r.message, 'problem');
      return false;
    }
    if (r.path !== null && 'unsavedAs' in r && r.unsavedAs !== undefined) {
      // A recovery copy: a new design of the source's name, unsaved; main keeps the copy as the window's, not its file.
      const took = await this.adopt(r.bytes, null, r.unsavedAs, r.path, r.companionText, r.companionUnread, { unsaved: true, name: r.unsavedAs, ...('unsavedTrusted' in r && r.unsavedTrusted ? { trustUnsaved: true } : {}) });
      this.answerMain(r, took);
      if (took) await this.loadLayers();
      return took;
    }
    if (r.path !== null && 'asNew' in r && r.asNew !== undefined) {
      // The sample ship: a design of its own in no file, so saving asks where it goes.
      const took = await this.adopt(r.bytes, null, baseName(r.path), baseName(r.path), r.companionText, r.companionUnread);
      this.answerMain(r, took);
      if (took) {
        this.outside.opened();
        await this.loadLayers();
      }
      return took;
    }
    if (r.path !== null && 'recovery' in r && r.recovery !== undefined) return this.offerRecovery(r, r.recovery);
    const name = r.path === null ? TEXT.document.untitled : baseName(r.path);
    const took = await this.adopt(r.bytes, r.path, name, r.path ?? name, r.companionText, r.companionUnread, { ...('unsavedTrusted' in r && r.unsavedTrusted ? { trustUnsaved: true } : {}), ...(r.companionInside ? { inside: true } : {}) });
    this.answerMain(r, took);
    // A new design is in no file: main drops the old one (its watch, its window) now that the page has let it go.
    if (took && r.path === null) {
      this.bridge.cleared();
      this.outside.opened();
    }
    if (took) this.tellIfOutside(r);
    if (took && r.path !== null) await this.loadLayers();
    if (took && r.lostNotes) await this.offerNotes(name, r.lostNotes);
    return took;
  }

  /** Claude hears it when the notes of the file just opened came from the file beside it or the copy on this PC. */
  private tellIfOutside(r: LoadResult & { ok: true }): void {
    if (r.path !== null && !r.companionInside && r.companionText !== null && this.unreadNow === null) this.notesTold = TEXT.claude.notesOutside(notesHeld(this.current.companion));
  }

  /**
   * The design just opened should have Drydock's notes in its file and hasn't: asks once whether to put back the copy on this
   * PC. With no copy (of damaged notes) it says so. Opened without them, the next save keeps that copy as an earlier one.
   */
  private async offerNotes(name: string, lost: LostNotes): Promise<void> {
    if (lost.text === null || lost.savedAt === null) return this.say(TEXT.companion.damaged(name), 'warning');
    const host = this.current;
    const when = new Date(lost.savedAt).toLocaleString();
    const answer = await this.bridge.ask({
      message: lost.why === 'damaged' ? TEXT.companion.damagedAsk(when) : TEXT.companion.lostAsk(when),
      buttons: [TEXT.companion.putBack, TEXT.companion.openWithout],
      cancelId: 1,
    });
    if (host !== this.current) return;
    if (answer === PUT_BACK && (await this.putNotesBack(lost.text, when))) {
      this.notesTold = TEXT.claude.notesPutBack(when, notesHeld(this.current.companion));
      return;
    }
    let held: string | null = null;
    try {
      const copy = op('inside.takeIn', { design: host.design as never, text: lost.text });
      if (copy.readable) held = notesHeld(copy.companion);
    } catch {
      // Without a count the line still says where the copy is.
    }
    this.notesTold = TEXT.claude.notesLost(when, held);
  }

  /** File › Bring Back Drydock's Notes: the copy of that `id` put into the open design. False when it couldn't be (said). */
  bringBackNotes(id: string, savedAt: number): Promise<boolean> {
    return this.queued(async () => {
      const text = await this.bridge.readNotes(id);
      if (text === null) {
        this.say(TEXT.companion.bringBack.gone, 'problem');
        return false;
      }
      return this.putNotesBack(text, new Date(savedAt).toLocaleString());
    });
  }

  /** The companion `text` in the place of the open design's, as one undo step; its paint layers are read from their files after it. */
  private async putNotesBack(text: string, when: string): Promise<boolean> {
    const host = this.current;
    let apart: readonly FacesApart[];
    try {
      // The edit's notes don't carry which joined faces the copy no longer finds, so they are asked for first.
      apart = op('inside.takeIn', { design: host.design as never, text }).facesApart;
      const change = await host.companionEdit(api.putBackNotes(text));
      for (const n of change?.notes ?? []) this.say(n, 'note');
    } catch (err) {
      this.say(err instanceof Error ? err.message : String(err), 'problem');
      return false;
    }
    if (host === this.current) {
      this.apartNow = apart;
      this.notify();
      await this.loadLayers();
    }
    this.say(TEXT.companion.backAgain(when), 'note');
    return true;
  }

  /**
   * The open design's paint layers read from its textures folder and given to the worker, one file at a time, with no undo
   * step, once main has moved to the design's folder. What the user should know of the files is said at the end. Main is
   * told which were loaded, for the state shown or one Undo brings back: those of them that are the files the design has on record, a save may replace. A restored
   * copy's own paint stays; its files are read all the same, so main knows them.
   */
  private async loadLayers(): Promise<void> {
    const host = this.current;
    await this.readLayers(host);
    // What other programs save from here on is news; what the files hold now is what was just read.
    if (host === this.current) this.outside.opened();
  }
  /** The layer files read for the open design that it had no hash of on record. */
  private readonly filesOffRecord = new Set<string>();
  /** Whether layer file `file` was read from disk when the design was opened, and the design had no record of what it held. */
  layerOffRecord(file: string): boolean {
    return this.filesOffRecord.has(file);
  }
  /** Gives the fonts the design names to the cores, and says which aren't there. */
  private async readFonts(host: DocumentHost): Promise<void> {
    const named = fontsOf(host.companion);
    if (!named.length) return;
    try {
      const got = await this.bridge.readFonts(named);
      if (host !== this.current) return;
      await host.giveFonts(got);
      const missing = named.filter((f) => !got.some((g) => g.sha256 === f.sha256));
      if (missing.length && host === this.current) this.say(TEXT.surface.fonts.missing([...new Set(missing.map((f) => f.file))]), 'warning');
    } catch (err) {
      this.say(err instanceof Error ? err.message : String(err), 'problem');
    }
  }
  private async readLayers(host: DocumentHost): Promise<void> {
    // The fonts first, so that a sheet is lettered once its layers are in.
    await this.readFonts(host);
    if (host !== this.current) return;
    const records = api.layerRecords(host.companion), files = records.map((l) => l.file);
    if (!files.length) return;
    const trouble: api.LayerTrouble[] = [], older: string[] = [];
    const load = async (some: Record<string, api.LayerBytes>): Promise<string[]> => {
      const r = await host.loadLayers(some);
      trouble.push(...r.trouble);
      older.push(...r.older);
      return r.loaded;
    };
    try {
      let bytes = 0;
      for (const file of files.slice(0, api.MAX_LAYER_FILES)) {
        const got = bytes < api.MAX_LAYER_FILE_BYTES ? ((await this.bridge.textureSources([file]))[file] ?? 'missing') : 'many';
        if (host !== this.current) return;
        if (typeof got !== 'string') bytes += got.length;
        const loaded = await load({ [file]: got });
        if (host !== this.current) return;
        if (loaded.includes(file) && records.some((l) => l.file === file && l.sha256 === null)) this.filesOffRecord.add(file);
        if (loaded.includes(file) || (typeof got !== 'string' && Object.hasOwn(host.companion.surface?.pixels ?? {}, file))) this.bridge.layersLoaded([file]);
      }
      const rest = files.slice(api.MAX_LAYER_FILES);
      if (rest.length) await load(Object.fromEntries(rest.map((f) => [f, 'many' as const])));
    } catch (err) {
      this.say(err instanceof Error ? err.message : String(err), 'problem');
    }
    if (host !== this.current) return;
    this.notify();
    for (const n of api.layerNotes(trouble, older)) this.say(n, 'warning');
  }

  /**
   * A design with a newer recovery copy: asks Restore / Open the saved design / Cancel. Restore opens the copy's bytes
   * (and its companion text, when one was kept) under the design's path and name, unsaved; main keeps the copy until a
   * save. Open the saved design opens the file and asks main to remove the copy. Cancel opens nothing. A copy whose
   * companion couldn't be read is read again when the user says so (`restoring`: they have chosen Restore already), and
   * main removes nothing of it.
   */
  private async offerRecovery(
    r: Extract<LoadResult, { ok: true }> & { path: string },
    copy: { bytes: Uint8Array; savedAt: number; companionText?: string; companionUnread?: string; older?: boolean; others?: string[]; unsavedTrusted?: boolean },
    restoring = false,
  ): Promise<boolean> {
    const name = baseName(r.path);
    const when = new Date(copy.savedAt).toLocaleString();
    // An older copy (made before the last save) is asked about as such: Discard opens the saved design and deletes it.
    const answer = restoring ? RESTORE : await this.bridge.ask({
      message: copy.older ? TEXT.recovery.askOlder(name, when) : TEXT.recovery.ask(name, when),
      ...(copy.others?.length ? { detail: TEXT.recovery.othersKept(copy.others.join(', ')) } : {}),
      buttons: [TEXT.recovery.restore, copy.older ? TEXT.recovery.discard : TEXT.recovery.openSaved, TEXT.buttons.cancel],
      cancelId: CANCEL,
    });
    let took = false;
    if (answer === RESTORE && copy.companionUnread !== undefined) {
      const how = await this.bridge.ask({
        message: TEXT.recovery.notesUnread(name, copy.companionUnread),
        buttons: [TEXT.recovery.tryAgain, TEXT.recovery.restoreWithout, TEXT.buttons.cancel],
        cancelId: CANCEL,
      });
      if (how === TRY_AGAIN) {
        // Asked before the read is answered: the file is this tab's as long, so main reads it for this one again and lets the first read go.
        const next = await this.bridge.openPath(r.path);
        return next.ok && next.recovery !== undefined ? this.offerRecovery(next, next.recovery, true) : this.takeResult(next);
      }
      if (how !== RESTORE_WITHOUT) {
        this.answerMain(r, false);
        return false;
      }
    }
    if (answer === RESTORE) {
      // A copy of a design whose companion couldn't be read has none of its own: the file beside the design is read again.
      const kept = copy.companionText !== undefined && copy.companionText !== NOTES_UNREAD;
      took = await this.adopt(copy.bytes, r.path, name, r.path, kept ? copy.companionText! : r.companionText, kept ? undefined : r.companionUnread, { unsaved: true, ...(!kept && r.companionInside ? { inside: true } : {}), ...(kept && copy.unsavedTrusted ? { trustUnsaved: true } : {}) });
    } else if (answer === OPEN_SAVED) {
      took = await this.adopt(r.bytes, r.path, name, r.path, r.companionText, r.companionUnread, r.companionInside ? { inside: true } : {});
    }
    this.answerMain(r, took);
    if (took && answer === OPEN_SAVED) this.tellIfOutside(r);
    if (took && copy.companionUnread !== undefined) this.say(TEXT.recovery.copyStays, 'warning');
    else if (took && answer === OPEN_SAVED) this.bridge.dropRecovery();
    if (took) await this.loadLayers();
    // A copy restored with its own notes has the newer ones.
    if (took && r.lostNotes && (answer === OPEN_SAVED || copy.companionText === undefined)) await this.offerNotes(name, r.lostNotes);
    return took;
  }

  /**
   * Opens `bytes` in the worker and swaps in its host; on a refusal reports it and keeps the current one. `unsaved`
   * opens it as unsaved changes (no state equals its saved mark); `name` names a design with no path; `inside`: the
   * companion that couldn't be read is in the design's own file.
   */
  private async adopt(
    bytes: Uint8Array,
    path: string | null,
    name: string,
    shownAs: string,
    companionText: string | null,
    companionUnread: string | undefined,
    opts: { unsaved?: boolean; name?: string; trustUnsaved?: boolean; inside?: boolean } = {},
  ): Promise<boolean> {
    let host: DocumentHost;
    let warnings: string[];
    let companionUnreadable: boolean;
    let facesApart: readonly FacesApart[];
    const text = companionUnread === undefined ? companionText : null;
    try {
      ({ host, warnings, companionUnreadable, facesApart } = await this.doc.open(bytes, text, { ...(companionUnread === undefined ? {} : { companionUnreadable: true }), ...(opts.trustUnsaved ? { trustUnsaved: true } : {}) }));
    } catch (err) {
      this.say(TEXT.cantOpen(shownAs, err instanceof Error ? err.message : String(err)), 'problem');
      return false;
    }
    this.outside.reset();
    this.swap(host);
    this.sheetNotes = [];
    this.toldSheets.clear();
    this.filesOffRecord.clear();
    if (opts.unsaved) host.saved = null;
    this.filePath = path;
    this.companionNow = text;
    this.trustNow = opts.trustUnsaved === true;
    // The file's own reason where it couldn't be read at all; else the core's words of its text.
    const told = companionUnread !== undefined ? [opts.inside ? TEXT.companion.newerOpened(name) : TEXT.companion.unread(api.companionPathOf(shownAs), companionUnread)]
      : text === NOTES_UNREAD ? [TEXT.recovery.openedWithoutNotes] : warnings;
    this.unreadNow = companionUnreadable ? told : null;
    this.apartNow = facesApart;
    this.notesTold = null;
    this.recoveredCopy = path === null && opts.name !== undefined;
    this.fileName = path === null ? (opts.name ?? host.design.name ?? TEXT.document.untitled) : name;
    this.diskState = null;
    this.notify();
    for (const w of told) this.say(w, 'warning');
    return true;
  }

  private swap(host: DocumentHost): void {
    this.unsubHost();
    this.current.dispose();
    this.current = host;
    this.unsubHost = this.bindHost(host);
  }

  /** The host's changes reach the state; a failed check is said once, until a result or another failure. */
  private bindHost(host: DocumentHost): () => void {
    let told: string | null = host.checks.failed;
    let had = named(host.design.name ?? '');
    const offChange = host.onChange((_change, _by, _said, record) => {
      const has = named(host.design.name ?? '');
      // A name taken off by stepping through the history is given again at the next save; one cleared by an edit stays.
      if (had && !has) this.nameUndone = record && ['undo', 'redo', 'takenBack'].includes(record.how) ? host : null;
      else if (has) this.nameUndone = null;
      had = has;
      // Not while a save gives layers other names: which files stay watched is known once it is done (OutsideEdits.saved).
      if (!this.settling) this.outside?.designChanged();
      this.notify();
    });
    const offChecks = host.onChecks(() => {
      const failed = host.checks.failed;
      if (failed !== null && failed !== told) this.say(TEXT.document.checksFailed(failed), 'problem');
      told = failed;
    });
    return () => {
      offChange();
      offChecks();
    };
  }

  /**
   * The document worker stopped and main started a new one. The design the page shows is written as a recovery copy,
   * then opened again on the new worker with the same path and name. It counts as unsaved, since the file may not
   * hold it; its undo history is gone. Much unsaved paint takes seconds to pack for the copy, so then the new worker is
   * asked for it as soon as it has the design, and the page packs it itself only when there is no worker to.
   */
  private workerLost(reason: string): void {
    const lostHost = this.current;
    const bytes = api.saveDesign(lostHost.design);
    // The companion as the page knows it: the latest a step told of, else what the open or the last save left. Of one that
    // couldn't be read, the copy says just that.
    const knownText = lostHost.companionText ?? this.companionNow;
    // With the 3D cursor where the page has it: the steps' companion text holds none (the document keeps it beside).
    // Its unsaved images go along as the page holds them, and the paint the files on disk don't have.
    // After a move it didn't take in, the files it knew are the old folder's: none counts as on disk.
    const movedOf = (): boolean => this.untaken?.host === lostHost && this.untaken.written.moved;
    const heldNow = (): api.HeldPaint => (movedOf() ? { ...lostHost.held, onDisk: [] } : lostHost.held);
    const held = heldNow();
    const kept = api.withCursor(knownText === null ? api.EMPTY_COMPANION : lostHost.companion, lostHost.cursor);
    const onDisk = new Set(held.onDisk);
    const layers = Object.keys(held.pixels).filter((f) => !onDisk.has(f));
    const unread = this.unreadNow !== null, none = knownText === null && kept === api.EMPTY_COMPANION;
    const copyHere = (): void => {
      // What a copy leaves out (a texture list kept as read, say), main tells the user once.
      let leftOut: api.RecoveryLeftOut[] = [];
      try {
        let keptText: string | null = unread ? NOTES_UNREAD : null;
        if (!unread && !none) {
          const made = op('inside.text', { on: { design: lostHost.design as never, companion: kept as never }, cursor: [...lostHost.cursor] as api.Vec3, layers });
          keptText = made.text;
          leftOut = [...made.leftOut];
        }
        this.bridge.recoverNow(bytes, keptText, leftOut);
      } catch (err) {
        console.error('the recovery copy could not be asked for', err);
      }
    };
    const byWorker = !unread && !none && reason !== TEXT.document.workerKeepsStopping && api.tilesToPack(held.pixels, layers) > PAGE_PACKS;
    if (!byWorker) copyHere();
    // Main has stopped starting the worker: there is nothing to open the design on.
    if (reason === TEXT.document.workerKeepsStopping) {
      this.say(reason, 'problem');
      return;
    }
    void this.queued(async () => {
      // An operation that was running when the worker stopped (a replace waiting on its question, say) may have opened
      // another design on the new worker since. That one is the window's now: the lost design stays in the copy only.
      if (this.current !== lostHost) {
        this.say(TEXT.document.workerRestarted(reason), 'warning');
        return;
      }
      let host: DocumentHost;
      let warnings: string[];
      // The latest companion the page was told of; else what the open or the last save left.
      const text = lostHost.companionText ?? this.companionNow;
      const reopenTrusted = lostHost.companionText !== null || this.trustNow;
      // Asked again: the save that was running may have moved the design since the worker was lost.
      const held = heldNow(), unmoved = movedOf();
      try {
        ({ host, warnings } = await this.doc.open(bytes, text, { ...(unread ? { companionUnreadable: true } : {}), ...(reopenTrusted ? { trustUnsaved: true } : {}), ...(lostHost.companion.surface ? { held } : {}) }));
      } catch (err) {
        if (byWorker) copyHere();
        this.say(TEXT.cantOpen(this.fileName, err instanceof Error ? err.message : String(err)), 'problem');
        return;
      }
      this.swap(host);
      // Pictures, sources and libraries that go by other names since the save: the lost worker never heard of them, and the
      // next save would name whatever has their old names in the new folder.
      const { untaken } = this;
      this.untaken = null;
      if (untaken?.host === lostHost) {
        const { renamed, libraryPaths } = untaken.written;
        this.untaken = { host, written: { ...untaken.written, moved: false } };
        const named = Object.keys(renamed).length === 0 || (await this.partOfSave(() => host.renameReferences({ ...renamed })));
        const linked = Object.keys(libraryPaths).length === 0 || (await this.partOfSave(() => host.renameLibraryPaths({ ...libraryPaths })));
        if (named && linked) this.untaken = null;
        // Lost once more on the way: the next loss goes on from here.
        if (host !== this.current) return;
      }
      // The new worker opened the companion's text, whose cursor may be older than the page's: it is sent after.
      const c = lostHost.cursor;
      if (host.cursor.some((x, i) => x !== c[i])) host.setCursor(c).catch((err: unknown) => console.warn('the 3D cursor could not be given to the new worker', err));
      host.saved = null;
      // The new host starts with no step text of its own, so a second loss before a save needs this, and its trust
      // (the worker's own text was trusted: round 3, N4).
      this.companionNow = text;
      this.trustNow = reopenTrusted;
      this.notify();
      // A copy made before the move was known leaves out paint it took to be on disk, so it is made again.
      if (byWorker || unmoved) this.bridge.recoverNow(null);
      for (const w of this.unreadNow ?? warnings) this.say(w, 'warning');
      this.say(TEXT.document.workerRestarted(reason), 'warning');
      // Layers the lost worker hadn't loaded yet are read now, and the new one knows no font.
      if (api.layerFiles(host.companion).some((f) => !Object.hasOwn(host.companion.surface?.pixels ?? {}, f))) await this.readLayers(host);
      else await this.readFonts(host);
      this.outside.resume();
    });
  }

  private notify(): void {
    this.bridge.setDocumentState({
      path: this.filePath,
      name: this.fileName,
      dirty: this.dirty,
      undoLabel: this.current.undoLabel,
      redoLabel: this.current.redoLabel,
    });
    tellEach(this.stateFns);
  }

  private say(text: string, kind: MessageKind): void {
    for (const fn of [...this.messageFns]) fn(text, kind);
  }
}
