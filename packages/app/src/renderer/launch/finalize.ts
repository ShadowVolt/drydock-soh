// SPDX-License-Identifier: MIT
// Finalize in the Launch column (Systems S1 Task 8, design §6.4 and §6.5): three stages in one part, there from the press that
// starts it until it is closed. The view and every tab stay usable meanwhile.
//   Stage 1 lists what refuses Finalize, a line a cause, from the page's own check of the design, and follows the design
//     as the user fixes it; Volumes over the hull offers Fit to hull volume. When nothing blocks, unsaved changes are saved (asked
//     once) and the pass starts.
//   Stage 2 shows the pass on a copy in the document worker with Stop: the offset, the hidden boxes each with a
//     checkbox, the volume and framework before and after, and the checks on the copy in the groups of the list of problems. Ticking a box runs the pass again.
//   Stage 3 names the file Finalize wrote and offers the library: the thumbnail with Reframe, the mode, Save to library.
// Every answer carries the epoch of the design it was made for (a count of the changes the page has seen): an answer
// for an earlier epoch is dropped and the dialog starts over, saying so, so nothing from an older run is shown over a
// newer design. The panel is built once and updated in place (el and syncChildren, dom.ts), so a box the user ticked
// keeps its focus when a new answer comes. Everything the game or the hook said is set as text, never as markup.
import * as api from '@drydock-soh/core/api';
import type { FinalizeAnswer } from '../../shared/doc-protocol';
import { shipAsItWas } from '../../shared/guide';
import type { DrydockBridge } from '../../shared/ipc';
import type { LibraryOutcome } from '../../shared/library';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { el, pngDataUrl, setText, syncChildren } from '../systems/dom';
import { groupDigits } from '../systems/volume-rows';
import { partWords } from '../view/part-names';
import { shownCauses } from '../checks/interior-checks';
import { causeLines, groupedLines, titleOf, type CauseLine } from './cause-lines';
import type { DocumentHost } from '../document';

/** What a Finalize run came to, for whoever opened it. `lines` are what Claude is told besides the path. */
export type FinalizeOutcome = { kind: 'written'; path: string; lines?: string[] } | { kind: 'refused' | 'closed' | 'failed'; text: string };

export interface OpenOptions {
  /** The suggestion ids to take, as Claude ticks them (the user ticks their own in the dialog). */
  accept?: string[];
  /** The Library panel's Save to library: with a final copy made from the design as saved, stage 3 opens at once. */
  thenLibrary?: boolean;
  /** Claude's finalize_design: what refuses it is the answer, and a copy the pass accepts is written without a press. */
  byClaude?: boolean;
  /** The mode stage 3 starts in. */
  mode?: 'anywhere' | 'designer';
}

/** What the dialog needs of the document host: the pass, the page's checks, edits and changes. */
export interface FinalizeHost {
  /** The design as shown: what its causes are told from. */
  readonly design: api.Design;
  finalizePlan(accept: readonly string[], onStep?: (s: api.FinalizeStep) => void): Promise<FinalizeAnswer>;
  finalizeStop(): void;
  onChange(fn: (e: api.ChangeEvent) => void): () => void;
  readonly checks: { readonly result: api.CheckResult | null; readonly updating: boolean; readonly failed: string | null };
  onChecks(fn: () => void): () => void;
  edit(label: string, edits: readonly api.Edit[]): Promise<unknown>;
  readonly companion: api.Companion;
}

/** What it needs of the tab's session: the open design and its saving. */
export interface FinalizeSession {
  readonly host: FinalizeHost;
  readonly path: string | null;
  readonly name: string;
  readonly dirty: boolean;
  save(): Promise<boolean>;
  onState(fn: () => void): () => void;
}

export type FinalizeBridge = Pick<
  DrydockBridge,
  'ask' | 'writeFinalCopy' | 'finalCopyOf' | 'libraryStatus' | 'libraryWant' | 'onLibraryStatus' | 'onLibrarySaid' | 'libraryPreview' | 'libraryFolder' | 'librarySave' | 'libraryCancel'
>;

export interface FinalizeDeps {
  /** The element it fills, shown while Finalize is open and hidden after. */
  parent: HTMLElement;
  session: FinalizeSession;
  bridge: FinalizeBridge;
  status: StatusFn;
  /** Publishes the view's camera, so the thumbnail is drawn from it. */
  tellView(): void;
  /** Show on a refusal: opens its cause in the list of problems by `key`, or goes to its `first` place when the list has none like it. */
  showCause(key: string, first: api.Problem): void;
  /** Show on a suggestion: frames its box, low and high corner in meters. A preview; nothing is added. */
  showBox(from: readonly number[], to: readonly number[]): void;
  /** See All: the list of problems. */
  openChecks(): void;
  /** Finalize opened or closed. */
  openChanged?(open: boolean): void;
  /** The hook's state for the status bar, under `key`; null once it isn't wanted. */
  gameStatus(key: string, text: string | null): void;
}

export interface FinalizePart {
  readonly isOpen: boolean;
  openFinalize(o?: OpenOptions): Promise<FinalizeOutcome>;
  /** Claude's save_to_library: the dialog at stage 3 (Finalize first when needed); answers once the user has pressed Save and the game answered, or closed the box. */
  saveToLibrary(o?: { mode?: 'anywhere' | 'designer' }): Promise<{ kind: 'sent'; outcome: LibraryOutcome } | { kind: 'closed'; text: string }>;
  close(): Promise<void>;
  /** The page goes away: a library request the game hasn't taken is withdrawn. */
  dispose(): void;
}

type Plan = Extract<FinalizeAnswer, { ok: true }>['plan'];
type Stage = 'none' | 'one' | 'two' | 'three';

/** The most refusals listed one by one; the rest are counted, with a way to the list of problems. */
const MAX_ROWS = 6;
const FEET_PER_METER = 3.28083989501312;

const baseName = (p: string): string => p.slice(Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')) + 1);
const isFinalPath = (p: string): boolean => /\.final\.soh$/i.test(baseName(p));
const message = (e: unknown): string => (e instanceof Error ? e.message : String(e));

/** `Name.final.SoH` for the design file at `path`. */
const finalNameOf = (path: string | null, fallback: string): string => `${path === null ? fallback : baseName(path).replace(/\.soh$/i, '')}.final.SoH`;

/** The offset in meters, signed, to three places: "x +0.067 m, y -0.024 m, z +0.010 m". */
function offsetWords(t: readonly number[]): string {
  const m = (v: number): string => `${v < 0 ? '-' : '+'}${Math.abs(v / FEET_PER_METER).toFixed(3)} m`;
  return `x ${m(t[0]!)}, y ${m(t[1]!)}, z ${m(t[2]!)}`;
}

function button(cls: string, text: string, on: () => void): HTMLButtonElement {
  const b = el('button', cls, text);
  b.type = 'button';
  b.addEventListener('click', () => on());
  return b;
}

interface RefusalEls {
  root: HTMLElement;
  text: HTMLElement;
  show: HTMLButtonElement;
  fit: HTMLButtonElement;
  note: HTMLElement;
  fix: HTMLElement;
  line: CauseLine;
}

interface SuggestionEls {
  root: HTMLElement;
  tick: HTMLInputElement;
  name: HTMLElement;
  gain: HTMLElement;
  why: HTMLElement;
  show: HTMLButtonElement;
}

class Part implements FinalizePart {
  private readonly root: HTMLElement;
  private readonly bridge: FinalizeBridge;
  private readonly session: FinalizeSession;
  private readonly titleEl = el('h2', 'title');
  private readonly noteEl = el('p', 'note');
  // stage 1
  private readonly stageOne = el('div', 'stage-one');
  private readonly checkingEl = el('p', 'checking');
  private readonly headOne = el('p', 'refusals-head', TEXT.finalize.refusalsHead);
  private readonly rowsEl = el('div', 'refusals');
  private readonly moreEl = el('p', 'more');
  private readonly openChecksBtn: HTMLButtonElement;
  private readonly followEl = el('p', 'follow', TEXT.finalize.refusalsFollow);
  private readonly refusalEls = new Map<string, RefusalEls>();
  // stage 2
  private readonly stageTwo = el('div', 'stage-two');
  private readonly progressEl = el('p', 'progress');
  private readonly staleEl = el('p', 'stale', TEXT.finalize.stale);
  private readonly stopBtn: HTMLButtonElement;
  private readonly againBtn: HTMLButtonElement;
  private readonly errorEl = el('p', 'error');
  private readonly planEl = el('div', 'plan');
  private readonly offsetEl = el('p', 'offset-line');
  private readonly nextBestEl = el('p', 'next-best');
  private readonly notesEl = el('div', 'notes');
  private readonly suggestionsHead = el('p', 'suggestions-head', TEXT.finalize.suggestionsHead);
  private readonly suggestionsEl = el('div', 'suggestions');
  private readonly noSuggestionsEl = el('p', 'no-suggestions', TEXT.finalize.noSuggestions);
  private readonly volumeEl = el('p', 'volume-line');
  private readonly frameworkEl = el('p', 'framework-line');
  private readonly checksEl = el('p', 'checks-line');
  private readonly checkListEl = el('div', 'check-list');
  /** The plan whose lines are drawn: they are made once, so one the user unfolded stays open. */
  private drawnPlan: Plan | null = null;
  private readonly nearEl = el('p', 'near-line');
  private readonly refusedEl = el('div', 'refused');
  private readonly writeBtn: HTMLButtonElement;
  private readonly suggestionEls = new Map<string, SuggestionEls>();
  // stage 3
  private readonly stageThree = el('div', 'stage-three');
  private readonly wroteEl = el('p', 'wrote');
  private readonly staleNoteEl = el('p', 'stale-note', TEXT.finalize.changedAfter);
  private readonly thumbBox = el('div', 'thumb');
  private readonly thumbHead = el('p', 'thumb-head', TEXT.finalize.thumbnail);
  private readonly thumbImg = el('img', 'thumb-img');
  private readonly thumbErr = el('p', 'thumb-error');
  private readonly reframeBtn: HTMLButtonElement;
  private readonly modeSel = el('select', 'mode');
  private readonly gamePicture = el('label', 'game-picture');
  private readonly gamePictureBox = el('input');
  private readonly gameStatusEl = el('p', 'game-status');
  private readonly waitingEl = el('p', 'waiting');
  private readonly stopNoteEl = el('p', 'stop-note', TEXT.finalize.stopWaitingNote);
  private readonly outcomeEl = el('div', 'outcome');
  private readonly outcomeText = el('p', 'outcome-text');
  private readonly outcomeLines = el('div', 'outcome-lines');
  private readonly sendBtn: HTMLButtonElement;
  private readonly stopWaitingBtn: HTMLButtonElement;
  private readonly againThreeBtn: HTMLButtonElement;
  private readonly closeBtn: HTMLButtonElement;

  // state
  private isOpenNow = false;
  private o: OpenOptions = {};
  private settle: ((r: FinalizeOutcome) => void) | null = null;
  private token = 0;
  private host: FinalizeHost;
  private offHost: (() => void)[] = [];
  private offSession: (() => void) | null = null;
  private stage: Stage = 'none';
  /** A count of the changes the page has seen since the dialog opened: an answer made for another count is stale. */
  private epoch = 0;
  private consent = false;
  private saving = false;
  private proceeding = false;
  private running = false;
  /** The last pass asked of the worker, until it answers: a pass stopped by a close ends at the worker's next step, and a new one asked before then is refused as running. */
  private passOpen: Promise<unknown> | null = null;
  private runSeq = 0;
  private writing = false;
  private sending = false;
  /** The question for the hook's folder is up. */
  private choosing = false;
  private ticked = false;
  private accept = new Set<string>();
  private plan: { plan: Plan; bytes: Uint8Array; source: string; epoch: number } | null = null;
  private stoppedText: string | null = null;
  private errorText: string | null = null;
  private step: { kind: api.FinalizeStep['kind']; done: number; of: number; within?: { done: number; of: number } } | null = null;
  private written: string | null = null;
  private lastWhy: string | null = null;
  private claudeSettled = false;
  private mode: 'anywhere' | 'designer' = 'anywhere';
  private staleThree = false;
  private previewSeq = 0;
  private said = '';
  private outcome: LibraryOutcome | null = null;
  private offStatus: (() => void) | null = null;
  private offSaid: (() => void) | null = null;
  private boxWanted = false;
  private waiters: ((r: { kind: 'sent'; outcome: LibraryOutcome } | { kind: 'closed'; text: string }) => void)[] = [];

  constructor(private readonly deps: FinalizeDeps) {
    this.root = deps.parent;
    this.bridge = deps.bridge;
    this.session = deps.session;
    this.host = deps.session.host;
    this.root.className = 'finalize-box';
    this.root.hidden = true;
    this.root.setAttribute('role', 'group');
    this.root.setAttribute('aria-label', TEXT.launch.finalize);

    const head = el('div', 'head');
    this.closeBtn = button('close', TEXT.finalize.close, () => void this.close());
    head.append(this.titleEl, this.closeBtn);
    this.noteEl.hidden = true;

    this.openChecksBtn = button('open-checks', TEXT.finalize.openChecks, () => deps.openChecks());
    this.stageOne.append(this.checkingEl, this.headOne, this.rowsEl, this.moreEl, this.openChecksBtn, this.followEl);

    this.stopBtn = button('stop', TEXT.finalize.stop, () => this.stop());
    this.againBtn = button('again', TEXT.finalize.again, () => this.again());
    this.writeBtn = button('write', '', () => void this.write());
    this.planEl.append(
      this.offsetEl, this.nextBestEl, this.notesEl, this.suggestionsHead, this.suggestionsEl, this.noSuggestionsEl,
      this.volumeEl, this.frameworkEl, this.checksEl, this.checkListEl, this.nearEl, this.refusedEl,
    );
    this.stageTwo.append(el('p', 'pass-head', TEXT.finalize.passHead), this.progressEl, this.staleEl, this.stopBtn, this.errorEl, this.againBtn, this.planEl, this.writeBtn);

    this.reframeBtn = button('reframe', TEXT.finalize.reframe, () => void this.preview());
    this.thumbImg.alt = '';
    this.thumbBox.append(this.thumbHead, this.thumbImg, this.thumbErr, this.reframeBtn);
    this.modeSel.append(new Option(TEXT.finalize.modeAnywhere, 'anywhere'), new Option(TEXT.finalize.modeDesigner, 'designer'));
    this.modeSel.value = 'anywhere';
    this.modeSel.addEventListener('change', () => {
      this.mode = this.modeSel.value === 'designer' ? 'designer' : 'anywhere';
      this.drawThree();
    });
    this.gamePictureBox.type = 'checkbox';
    this.gamePicture.append(this.gamePictureBox, TEXT.library.gamePicture);
    this.sendBtn = button('send', TEXT.finalize.saveToLibrary, () => void this.send());
    this.stopWaitingBtn = button('stop-waiting', TEXT.finalize.stopWaiting, () => void this.bridge.libraryCancel().catch(() => ''));
    this.againThreeBtn = button('finalize-again', TEXT.finalize.finalizeAgain, () => this.again());
    this.outcomeEl.append(this.outcomeText, this.outcomeLines);
    const modeRow = el('div', 'mode-row');
    modeRow.append(el('span', 'mode-label', TEXT.finalize.mode), this.modeSel);
    this.stageThree.append(
      this.wroteEl, this.staleNoteEl, this.thumbBox, modeRow, this.gamePicture, this.gameStatusEl, this.waitingEl, this.stopNoteEl, this.stopWaitingBtn,
      this.outcomeEl, this.sendBtn, this.againThreeBtn,
    );

    // What shows only sometimes starts hidden; the drawing code shows it when it applies.
    for (const e of [
      this.writeBtn, this.againBtn, this.stopBtn, this.errorEl, this.staleEl, this.planEl, this.nextBestEl, this.nearEl, this.refusedEl, this.progressEl,
      this.waitingEl, this.stopNoteEl, this.stopWaitingBtn, this.outcomeEl, this.staleNoteEl, this.againThreeBtn, this.gamePicture, this.thumbErr, this.moreEl, this.openChecksBtn,
    ]) e.hidden = true;
    this.root.append(head, this.noteEl, this.stageOne, this.stageTwo, this.stageThree);
    this.root.addEventListener('keydown', (e) => {
      if ((e as unknown as KeyboardEvent).code === 'Escape' && !this.sending) void this.close();
    });
    this.showStage();
  }

  get isOpen(): boolean {
    return this.isOpenNow;
  }

  // ------------------------------------------------------------------ opening and closing

  openFinalize(o: OpenOptions = {}): Promise<FinalizeOutcome> {
    if (this.isOpenNow) return Promise.resolve({ kind: 'refused', text: TEXT.finalize.running });
    const path = this.session.path;
    if (path !== null && isFinalPath(path)) return Promise.resolve({ kind: 'refused', text: TEXT.finalize.isFinalCopy(baseName(path)) });
    this.token += 1;
    this.o = o;
    this.isOpenNow = true;
    this.stage = 'none';
    this.epoch = 0;
    this.consent = false;
    this.saving = false;
    this.proceeding = false;
    this.running = false;
    this.writing = false;
    this.sending = false;
    this.choosing = false;
    this.ticked = false;
    this.accept = new Set(o.accept ?? []);
    this.plan = null;
    this.stoppedText = null;
    this.errorText = null;
    this.step = null;
    this.written = null;
    this.lastWhy = null;
    this.claudeSettled = false;
    this.mode = o.mode ?? 'anywhere';
    this.modeSel.value = this.mode;
    this.staleThree = false;
    this.outcome = null;
    this.said = '';
    this.setNote('');
    this.titleEl.textContent = TEXT.finalize.title(this.session.name);
    this.host = this.session.host;
    this.listen();
    this.root.hidden = false;
    this.showStage();
    this.deps.openChanged?.(true);
    const done = new Promise<FinalizeOutcome>((resolve) => (this.settle = resolve));
    void this.begin();
    return done;
  }

  private live(t: number): boolean {
    return this.isOpenNow && t === this.token;
  }

  private listen(): void {
    this.unlisten();
    const host = this.host;
    this.offHost = [host.onChange((e) => (shipAsItWas(e) ? this.marked() : this.changed())), host.onChecks(() => this.refreshOne())];
    this.offSession = this.session.onState(() => {
      setText(this.titleEl, TEXT.finalize.title(this.session.name));
      if (this.session.host === this.host || this.saving) return;
      // Another design in the tab (a reload, say): what the dialog knew is of the old one, so it starts over.
      const was = this.host;
      this.host = this.session.host;
      this.listen();
      if (this.running) was.finalizeStop();
      this.epoch += 1;
      this.consent = false;
      this.accept.clear();
      this.restart(TEXT.finalize.restarted);
    });
  }

  private unlisten(): void {
    for (const off of this.offHost) off();
    this.offHost = [];
    this.offSession?.();
    this.offSession = null;
  }

  /** A save may have given the tab another host (Save As on a new design): the same design, so the dialog just follows it. */
  private adoptHost(): void {
    if (this.session.host === this.host) return;
    this.host = this.session.host;
    this.listen();
  }

  private async begin(): Promise<void> {
    const t = this.token;
    if (this.o.thenLibrary && !this.session.dirty) {
      let have: string | null = null;
      try {
        have = await this.bridge.finalCopyOf();
      } catch {
        have = null;
      }
      if (!this.live(t)) return;
      if (have !== null && !this.session.dirty) {
        this.written = have;
        this.enterThree();
        return;
      }
    }
    const ok = await this.ensureSaved();
    if (!this.live(t)) return;
    if (!ok) return this.closeUnstarted();
    this.stage = 'one';
    this.showStage();
    this.refreshOne();
  }

  /** The user cancelled the save, or it failed: nothing was started, so the dialog closes with that said. */
  private closeUnstarted(): void {
    this.shutdown();
    this.finish({ kind: 'closed', text: this.lastWhy ?? TEXT.finalize.cancelled });
    this.flush({ kind: 'closed', text: TEXT.library.boxClosed });
  }

  /** Ends the dialog: the user's Close, or the page going away. What was written is the outcome. */
  async close(): Promise<void> {
    if (!this.isOpenNow) return;
    const sending = this.sending;
    this.shutdown();
    if (sending) await this.bridge.libraryCancel().catch(() => '');
    this.finish(this.written !== null ? { kind: 'written', path: this.written } : { kind: 'closed', text: this.lastWhy ?? TEXT.finalize.cancelled });
    this.flush({ kind: 'closed', text: TEXT.library.boxClosed });
  }

  dispose(): void {
    if (!this.isOpenNow) return;
    const sending = this.sending;
    this.shutdown();
    if (sending) void this.bridge.libraryCancel().catch(() => '');
    this.finish({ kind: 'closed', text: this.lastWhy ?? TEXT.finalize.cancelled });
    this.flush({ kind: 'closed', text: TEXT.library.boxClosed });
  }

  /** Stops everything the open dialog had running; the dialog is closed after this. */
  private shutdown(): void {
    this.isOpenNow = false;
    this.token += 1;
    if (this.running) this.host.finalizeStop();
    this.running = false;
    this.unlisten();
    this.leaveThree();
    this.root.hidden = true;
    this.stage = 'none';
    this.deps.openChanged?.(false);
  }

  private finish(r: FinalizeOutcome): void {
    const settle = this.settle;
    this.settle = null;
    settle?.(r);
  }

  private flush(r: { kind: 'sent'; outcome: LibraryOutcome } | { kind: 'closed'; text: string }): void {
    const w = this.waiters;
    this.waiters = [];
    for (const fn of w) fn(r);
  }

  saveToLibrary(o: { mode?: 'anywhere' | 'designer' } = {}): Promise<{ kind: 'sent'; outcome: LibraryOutcome } | { kind: 'closed'; text: string }> {
    return new Promise((resolve) => {
      this.waiters.push(resolve);
      if (this.isOpenNow) {
        if (o.mode) {
          this.mode = o.mode;
          this.modeSel.value = o.mode;
          this.drawThree();
        }
        return;
      }
      void this.openFinalize({ thenLibrary: true, ...(o.mode ? { mode: o.mode } : {}) }).then((r) => {
        // A refusal (a design that is a final copy) is the answer; a dialog the user closed flushed its waiters already.
        if (r.kind === 'refused') this.flush({ kind: 'closed', text: r.text });
      });
    });
  }

  // ------------------------------------------------------------------ keeping the design in step

  /** A tick in the guide, or something ignored or shown again: the pass and its copy stay good, and the checks on the copy are told anew. */
  private marked(): void {
    if (!this.isOpenNow || this.stage !== 'two' || this.drawnPlan === null) return;
    this.drawnPlan = null;
    this.drawTwo();
  }

  /** The design changed: stage 1 follows it, stage 2 starts over, a written copy is marked as made for an older design. */
  private changed(): void {
    if (!this.isOpenNow) return;
    this.epoch += 1;
    switch (this.stage) {
      case 'one':
        // A later save is asked again: the first answer was for the design as it was then.
        this.consent = false;
        this.refreshOne();
        break;
      case 'two':
        this.consent = false;
        this.accept.clear();
        if (this.running) this.host.finalizeStop();
        else if (!this.writing) this.restart(TEXT.finalize.restarted);
        break;
      case 'three':
        this.consent = false;
        this.staleThree = true;
        this.drawThree();
        break;
      default:
        break;
    }
  }

  private setNote(text: string): void {
    setText(this.noteEl, text);
    this.noteEl.hidden = text === '';
  }

  /** Back to stage 1 with `note` saying why; the design is checked again, and the pass runs when nothing blocks. */
  private restart(note: string): void {
    if (!this.isOpenNow) return;
    this.setNote(note);
    this.plan = null;
    this.stoppedText = null;
    this.errorText = null;
    this.step = null;
    this.staleThree = false;
    if (this.stage === 'three') this.leaveThree();
    this.stage = 'one';
    this.showStage();
    this.refreshOne();
  }

  private again(): void {
    this.accept.clear();
    this.restart('');
  }

  // ------------------------------------------------------------------ stage 1

  /** Saves unsaved changes, asking once; a design with no file goes to Save As. False when the user cancelled or the save failed. */
  private async ensureSaved(): Promise<boolean> {
    const s = this.session;
    if (s.path !== null && !s.dirty) return true;
    if (s.path !== null && !this.consent) {
      let a = 1;
      try {
        a = await this.bridge.ask({ message: TEXT.finalize.saveAsk(s.name), detail: TEXT.finalize.saveAskDetail, buttons: this.o.byClaude ? [TEXT.claude.saveAndFinalize, TEXT.claude.dontFinalize] : [TEXT.buttons.save, TEXT.buttons.cancel], cancelId: 1 });
      } catch {
        a = 1;
      }
      if (a !== 0) {
        this.lastWhy = TEXT.finalize.cancelled;
        return false;
      }
    }
    this.consent = true;
    this.saving = true;
    let ok = false;
    try {
      ok = await s.save();
    } catch {
      ok = false;
    } finally {
      this.saving = false;
    }
    if (this.isOpenNow) this.adoptHost();
    if (!ok) this.lastWhy = TEXT.finalize.saveFailed;
    return ok;
  }

  /** A tick in the guide leaves the pass and its copy good and the ship unsaved, and main takes a copy of a saved ship alone: saved first, asked as at the start. */
  private tickSaved(): Promise<boolean> {
    return this.session.dirty ? this.ensureSaved() : Promise.resolve(true);
  }

  private refreshOne(): void {
    if (!this.isOpenNow || this.stage !== 'one') return;
    const c = this.host.checks;
    if (c.result === null || c.updating) {
      this.drawChecking(c.result === null && c.failed !== null ? TEXT.finalize.checkFailed(c.failed) : TEXT.finalize.checking, c.result !== null);
      return;
    }
    const rows = api.finalizeRefusals(c.result);
    if (rows.length > 0) {
      this.drawRows(rows);
      this.refuseForClaude(TEXT.finalize.refusalsHead, rows);
      return;
    }
    void this.proceed();
  }

  private async proceed(): Promise<void> {
    if (this.proceeding) return;
    this.proceeding = true;
    const t = this.token;
    const e0 = this.epoch;
    let ok = false;
    try {
      ok = await this.ensureSaved();
    } finally {
      if (this.token === t) this.proceeding = false;
    }
    if (!this.live(t)) return;
    if (!ok) return this.closeUnstarted();
    // A change came while the save was asked or made: look at the design again before the pass.
    if (this.epoch !== e0 || this.stage !== 'one') {
      this.refreshOne();
      return;
    }
    void this.runPass();
  }

  /** The checking line; with `keepList` (the checks are updating after an edit) the list drawn stays, and the next result updates it in place. */
  private drawChecking(text: string, keepList = false): void {
    setText(this.checkingEl, text);
    this.checkingEl.hidden = false;
    if (keepList && !this.rowsEl.hidden) return;
    this.headOne.hidden = true;
    this.followEl.hidden = true;
    this.moreEl.hidden = true;
    this.openChecksBtn.hidden = true;
    this.rowsEl.hidden = true;
  }

  private rowFor(line: CauseLine): HTMLElement {
    const { key } = line;
    let r = this.refusalEls.get(key);
    if (!r) {
      const root = el('div', 'refusal');
      root.dataset.key = key;
      const text = el('span', 'refusal-text');
      const show = button('show', TEXT.finalize.show, () => this.deps.showCause(key, r!.line.first));
      const fit = button('fit', TEXT.systems.fit, () => void this.fit());
      const note = el('p', 'fit-note', TEXT.finalize.fitNote);
      const todo = el('p', 'todo');
      root.append(text, todo, show, fit, note);
      r = { root, text, show, fit, note, fix: todo, line };
      this.refusalEls.set(key, r);
    }
    r.line = line;
    setText(r.text, titleOf(line));
    setText(r.fix, line.words.fix);
    r.fit.hidden = line.id !== 'volumes-over-hull';
    r.note.hidden = line.id !== 'volumes-over-hull';
    return r.root;
  }

  private drawRows(refusals: readonly api.Problem[]): void {
    const rows = causeLines(this.host.design, this.host.companion, refusals).lines;
    this.checkingEl.hidden = true;
    this.headOne.hidden = false;
    this.followEl.hidden = false;
    this.rowsEl.hidden = false;
    // Volumes over the hull first: their Fit is one press, and it must not fall among the rows counted only.
    const over = rows.filter((p) => p.id === 'volumes-over-hull');
    const shown = [...over, ...rows.filter((p) => p.id !== 'volumes-over-hull')].slice(0, MAX_ROWS);
    syncChildren(this.rowsEl, shown.map((p) => this.rowFor(p)));
    const live = new Set(shown.map((p) => p.key));
    for (const k of [...this.refusalEls.keys()]) if (!live.has(k)) this.refusalEls.delete(k);
    const more = rows.length - shown.length;
    this.moreEl.hidden = more <= 0;
    this.openChecksBtn.hidden = more <= 0;
    if (more > 0) setText(this.moreEl, TEXT.finalize.moreRows(more));
  }

  /** One undo step: the volumes fitted to the hull volume, as the Systems tab's Fit does. The list follows the new check. */
  private async fit(): Promise<void> {
    try {
      await this.host.edit(TEXT.systems.label.fit, api.handEdits([api.fitVolumes()], this.host.companion));
    } catch (e) {
      this.deps.status(message(e), 'problem');
    }
  }

  /** Claude's call is answered by what refuses Finalize, listed; the dialog stays open for the user. */
  private refuseForClaude(head: string, rows: readonly api.Problem[]): void {
    if (!this.o.byClaude || this.claudeSettled) return;
    this.claudeSettled = true;
    this.finish({ kind: 'refused', text: [head, ...rows.map((p) => `- ${p.title} ${p.detail} ${p.fix}`.trim())].join('\n') });
  }

  // ------------------------------------------------------------------ stage 2

  private async runPass(): Promise<void> {
    if (!this.isOpenNow) return;
    const t = this.token;
    const host = this.host;
    const epoch = this.epoch;
    const run = ++this.runSeq;
    this.stage = 'two';
    this.running = true;
    this.ticked = false;
    this.stoppedText = null;
    this.errorText = null;
    this.step = null;
    this.showStage();
    // An earlier pass (stopped by a close) is still ending: its answer comes first, so this pass isn't refused as running.
    if (this.passOpen) {
      await this.passOpen;
      if (run !== this.runSeq || !this.live(t) || host !== this.host) return;
    }
    let ans: FinalizeAnswer;
    try {
      const asked = host.finalizePlan([...this.accept], (s) => {
        if (run !== this.runSeq || !this.live(t)) return;
        this.step = { kind: s.kind, done: s.done, of: s.of, ...(s.within ? { within: { done: s.within.done, of: s.within.of } } : {}) };
        this.drawTwo();
      });
      const open = asked.then(() => undefined, () => undefined).then(() => void (this.passOpen === open && (this.passOpen = null)));
      this.passOpen = open;
      ans = await asked;
    } catch (e) {
      ans = { ok: false, refused: message(e) };
    }
    if (run !== this.runSeq || !this.live(t) || host !== this.host) return;
    this.running = false;
    // An edit came while the pass ran, or the worker found the design moved on: the answer is for an older design.
    if (this.epoch !== epoch || ('stale' in ans && ans.stale)) {
      this.accept.clear();
      this.consent = false;
      this.restart(TEXT.finalize.restarted);
      return;
    }
    if (this.ticked) {
      void this.runPass();
      return;
    }
    if (ans.ok) {
      this.plan = { plan: ans.plan, bytes: ans.bytes, source: ans.source, epoch };
      this.drawTwo();
      if (ans.plan.refusals.length > 0) {
        this.refuseForClaude(TEXT.finalize.refusedAfter(this.stepName(ans.plan.refusedAt)), ans.plan.refusals);
      } else if (this.o.byClaude && !this.claudeSettled) {
        void this.write();
      }
      return;
    }
    if ('refusals' in ans) {
      this.stage = 'one';
      this.showStage();
      this.drawRows(ans.refusals);
      this.refuseForClaude(TEXT.finalize.refusalsHead, ans.refusals);
      return;
    }
    if ('refused' in ans) {
      if (ans.refused === TEXT.finalize.stopped) this.stoppedText = TEXT.finalize.stoppedLine;
      else this.errorText = ans.refused;
      this.plan = null;
      this.drawTwo();
      if (this.o.byClaude && !this.claudeSettled) {
        this.claudeSettled = true;
        this.finish({ kind: 'refused', text: ans.refused });
      }
    }
  }

  private stop(): void {
    if (this.running) this.host.finalizeStop();
  }

  private stepName(at: api.FinalizeStep['kind'] | 'design' | null): string {
    return at === null || at === 'design' ? TEXT.finalize.step.design : TEXT.finalize.step[at];
  }

  private finalName(): string {
    return finalNameOf(this.session.path, this.session.name);
  }

  private suggestionRow(s: Plan['suggestions'][number]): HTMLElement {
    let r = this.suggestionEls.get(s.id);
    if (!r) {
      const root = el('div', 'suggestion');
      root.dataset.id = s.id;
      const tick = el('input', 'tick');
      tick.type = 'checkbox';
      tick.addEventListener('change', () => this.tickChanged(s.id, tick.checked));
      const name = el('span', 'suggestion-name');
      const gain = el('span', 'gain');
      const show = button('show', TEXT.finalize.show, () => this.deps.showBox(s.from, s.to));
      const why = el('p', 'why');
      root.append(tick, name, gain, show, why);
      r = { root, tick, name, gain, why, show };
      this.suggestionEls.set(s.id, r);
    }
    const near = partWords(this.host.design, this.host.companion, s.near) ?? TEXT.finalize.aHull;
    setText(r.name, s.kind === 'core' ? TEXT.finalize.coreRow(near) : TEXT.finalize.stackedRow(near));
    setText(r.gain, TEXT.finalize.gainOf(groupDigits(s.gain)));
    setText(r.why, s.kind === 'stacked' ? TEXT.finalize.stackedWhy[s.by] : '');
    r.why.hidden = s.kind !== 'stacked';
    if (r.tick.checked !== this.accept.has(s.id)) r.tick.checked = this.accept.has(s.id);
    return r.root;
  }

  /** The user ticked or unticked a box: the pass runs again for the new set, after the one running, if any. */
  private tickChanged(id: string, on: boolean): void {
    if (on) this.accept.add(id);
    else this.accept.delete(id);
    const waiting = this.ticked;
    this.ticked = true;
    if (!this.running) {
      void this.runPass();
      return;
    }
    // The pass running is for the old set: stop it (once), and the pass for the new set starts when it answers.
    if (!waiting) this.host.finalizeStop();
    this.drawTwo();
  }

  /** Draws stage 2 from the state: the progress or what stopped it, and the plan when there is one. */
  private drawTwo(): void {
    if (this.stage !== 'two') return;
    const running = this.running;
    const p = this.plan;
    this.progressEl.hidden = !(running || this.stoppedText !== null);
    if (running) {
      const s = this.step;
      const name = s ? TEXT.finalize.step[s.kind] : TEXT.finalize.step.offset;
      const text = s ? (s.within ? TEXT.finalize.stepWithin(name, s.done + 1, s.of, s.within.done, s.within.of) : TEXT.finalize.stepOf(name, s.done + 1, s.of)) : TEXT.finalize.step.offset;
      setText(this.progressEl, text);
    } else if (this.stoppedText !== null) setText(this.progressEl, this.stoppedText);
    this.stopBtn.hidden = !running;
    this.staleEl.hidden = !(running && p !== null);
    setText(this.errorEl, this.errorText ?? '');
    this.errorEl.hidden = this.errorText === null;
    this.againBtn.hidden = running || p !== null || (this.stoppedText === null && this.errorText === null);
    this.planEl.hidden = p === null;
    this.planEl.classList.toggle('dim', running);
    if (p !== null) this.drawPlan(p.plan);
    const refused = p !== null && p.plan.refusals.length > 0;
    this.writeBtn.hidden = p === null || refused;
    setText(this.writeBtn, this.writing ? TEXT.finalize.writing : TEXT.finalize.write(this.finalName()));
    this.writeBtn.disabled = running || this.writing || this.ticked;
  }

  private drawPlan(plan: Plan): void {
    if (plan.offset) setText(this.offsetEl, TEXT.finalize.offsetMoved(offsetWords(plan.offset.offsetFt), groupDigits(plan.offset.gain)));
    else setText(this.offsetEl, TEXT.finalize.offsetNone);
    const next = plan.offset !== null && plan.passedOver !== null;
    this.nextBestEl.hidden = !next;
    if (next) setText(this.nextBestEl, TEXT.finalize.offsetNextBest(groupDigits(plan.offset!.gain), groupDigits(plan.passedOver!.gain)));
    this.notesEl.replaceChildren(...plan.notes.map((n) => el('p', 'note-line', n)));
    syncChildren(this.suggestionsEl, plan.suggestions.map((s) => this.suggestionRow(s)));
    const ids = new Set(plan.suggestions.map((s) => s.id));
    for (const k of [...this.suggestionEls.keys()]) if (!ids.has(k)) this.suggestionEls.delete(k);
    this.noSuggestionsEl.hidden = plan.suggestions.length > 0;
    this.suggestionsHead.hidden = plan.suggestions.length === 0;
    setText(this.volumeEl, TEXT.finalize.volumeAfter(groupDigits(plan.volume.after), groupDigits(plan.volume.before)));
    setText(this.frameworkEl, TEXT.finalize.frameworkAfter(groupDigits(plan.framework.before), groupDigits(plan.framework.after)));
    this.nearEl.hidden = plan.nearLimit === null;
    if (plan.nearLimit) setText(this.nearEl, `${plan.nearLimit.title} ${plan.nearLimit.detail}`.trim());
    const refused = plan.refusals.length > 0;
    this.refusedEl.hidden = !refused;
    if (plan === this.drawnPlan) return;
    this.drawnPlan = plan;
    const { lines, ignored } = causeLines(this.host.design, this.host.companion, plan.check.problems);
    // Counted as the list's own Ignored line counts: the pass's checks have none of the interior's problems.
    const left = shownCauses(this.host as unknown as DocumentHost)?.ignored.length ?? ignored;
    setText(this.checksEl, lines.some((l) => l.weight !== 'detail') ? TEXT.finalize.checksHead : TEXT.finalize.checksClean);
    this.checkListEl.replaceChildren(...groupedLines(lines), ...(left ? [el('p', 'note-line', TEXT.finalize.ignoredToo(left))] : []));
    this.refusedEl.replaceChildren(
      ...(refused
        ? [
            el('p', 'refused-head', TEXT.finalize.refusedAfter(this.stepName(plan.refusedAt))),
            ...causeLines(this.host.design, this.host.companion, plan.refusals).lines.map((x) => el('p', 'refused-row', `${titleOf(x)}. ${x.words.fix}`)),
          ]
        : []),
    );
  }

  /** What Drydock keeps of the copy on this PC (rooms, names, what is ignored), as it stands now; null when it can't be made, which stops no copy. */
  private notesFor(plan: Plan): string | null {
    try {
      return api.finalNotes(this.host.design, this.host.companion, plan.offset?.offsetFt ?? [0, 0, 0]);
    } catch (e) {
      console.warn(`the final copy's notes couldn't be made: ${message(e)}`);
      return null;
    }
  }

  /** Writes the pass's copy beside the design; near the compressed limit it asks once more. */
  private async write(): Promise<void> {
    const cur = this.plan;
    if (!cur || this.writing || this.running || this.ticked || cur.plan.refusals.length > 0) return;
    this.writing = true;
    const t = this.token;
    this.errorText = null;
    this.drawTwo();
    try {
      const saved = await this.tickSaved();
      if (!this.live(t)) return;
      if (this.epoch !== cur.epoch) {
        this.consent = false;
        this.restart(TEXT.finalize.restarted);
        return;
      }
      if (saved && cur.plan.nearLimit) {
        let a = 1;
        try {
          a = await this.bridge.ask({ message: TEXT.finalize.nearAsk, detail: TEXT.finalize.nearDetail(cur.plan.nearLimit.detail), buttons: [TEXT.finalize.writeAnyway, TEXT.finalize.dontWrite], cancelId: 1 });
        } catch {
          a = 1;
        }
        if (a !== 0 || !this.live(t)) return;
        if (this.epoch !== cur.epoch) {
          // The design changed while the question was open: the copy is of the design before, so nothing is written.
          this.consent = false;
          this.restart(TEXT.finalize.restarted);
          return;
        }
      }
      let r: { ok: true; path: string } | { ok: false; text: string };
      try {
        r = saved ? await this.bridge.writeFinalCopy(cur.bytes, cur.source, this.notesFor(cur.plan)) : { ok: false, text: TEXT.finalize.unsaved };
      } catch (e) {
        r = { ok: false, text: message(e) };
      }
      if (!this.live(t)) return;
      if (!r.ok) {
        this.errorText = r.text;
        if (this.o.byClaude && !this.claudeSettled) {
          this.claudeSettled = true;
          this.finish({ kind: 'failed', text: r.text });
        }
        return;
      }
      this.written = r.path;
      if (this.o.byClaude && !this.claudeSettled) {
        this.claudeSettled = true;
        this.finish({ kind: 'written', path: r.path, lines: this.claudeLines(cur.plan) });
      }
      if (this.epoch !== cur.epoch) {
        // Edited while it was written: the file is of the design as saved, and the dialog starts over from the design now.
        this.consent = false;
        this.restart(TEXT.finalize.restarted);
        return;
      }
      this.enterThree();
    } finally {
      this.writing = false;
      if (this.isOpenNow && this.stage === 'two') this.drawTwo();
    }
  }

  /** What Claude is told besides the path: the figures, the offset, each box added, the size warning and the pass's notes. */
  private claudeLines(plan: Plan): string[] {
    const out: string[] = [TEXT.finalize.volumeAfter(groupDigits(plan.volume.after), groupDigits(plan.volume.before)), TEXT.finalize.frameworkAfter(groupDigits(plan.framework.before), groupDigits(plan.framework.after))];
    if (plan.offset) out.push(TEXT.finalize.offsetMoved(offsetWords(plan.offset.offsetFt), groupDigits(plan.offset.gain)));
    if (plan.offset && plan.passedOver) out.push(TEXT.finalize.offsetNextBest(groupDigits(plan.offset.gain), groupDigits(plan.passedOver.gain)));
    for (const id of plan.accepted) {
      const s = plan.suggestions.find((x) => x.id === id);
      if (s) out.push(TEXT.finalize.claudeAdded(id, groupDigits(s.gain)));
    }
    if (plan.nearLimit) out.push(`${plan.nearLimit.title} ${plan.nearLimit.detail}`.trim());
    out.push(...plan.notes);
    return out;
  }

  // ------------------------------------------------------------------ stage 3

  private enterThree(): void {
    this.stage = 'three';
    this.staleThree = false;
    this.outcome = null;
    this.said = '';
    this.showStage();
    this.drawThree();
    this.boxWanted = true;
    this.bridge.libraryWant('box', true);
    this.offStatus?.();
    this.offStatus = this.bridge.onLibraryStatus((_s, text) => this.setGame(text));
    void this.bridge.libraryStatus().then((r) => this.isOpenNow && this.stage === 'three' && this.setGame(r.text), () => undefined);
    void this.preview();
  }

  private leaveThree(): void {
    this.offStatus?.();
    this.offStatus = null;
    this.offSaid?.();
    this.offSaid = null;
    if (this.boxWanted) {
      this.boxWanted = false;
      this.bridge.libraryWant('box', false);
      this.deps.gameStatus('finalize', null);
    }
  }

  private setGame(text: string): void {
    setText(this.gameStatusEl, text);
    this.deps.gameStatus('finalize', text);
  }

  private async preview(): Promise<void> {
    const seq = ++this.previewSeq;
    this.deps.tellView();
    let r: { png: Uint8Array } | { error: string };
    try {
      r = await this.bridge.libraryPreview();
    } catch (e) {
      r = { error: message(e) };
    }
    if (seq !== this.previewSeq || !this.isOpenNow || this.stage !== 'three') return;
    if ('png' in r) {
      this.thumbImg.src = pngDataUrl(r.png);
      this.thumbImg.hidden = false;
      this.thumbErr.hidden = true;
    } else {
      this.thumbImg.hidden = true;
      setText(this.thumbErr, r.error);
      this.thumbErr.hidden = false;
    }
  }

  private drawThree(): void {
    if (this.stage !== 'three') return;
    const file = this.written === null ? this.finalName() : baseName(this.written);
    setText(this.wroteEl, TEXT.finalize.wrote(file, this.session.name));
    const sending = this.sending;
    const outcome = this.outcome;
    this.staleNoteEl.hidden = !this.staleThree;
    this.gamePicture.hidden = this.mode !== 'designer';
    this.waitingEl.hidden = !sending;
    if (sending) setText(this.waitingEl, this.said === '' ? TEXT.finalize.waitingForGame : this.said);
    this.stopNoteEl.hidden = !sending;
    this.stopWaitingBtn.hidden = !sending;
    this.outcomeEl.hidden = outcome === null;
    if (outcome) {
      const text = outcome.kind === 'refused' && this.written !== null ? `${outcome.text} ${TEXT.finalize.fileStays(this.written)}` : outcome.text;
      setText(this.outcomeText, text);
      this.outcomeLines.replaceChildren(...outcome.lines.map((l) => el('p', 'outcome-line', l)));
    }
    this.sendBtn.hidden = this.staleThree || (outcome?.kind === 'needsFinalize');
    this.sendBtn.disabled = sending;
    this.modeSel.disabled = sending;
    this.againThreeBtn.hidden = !(this.staleThree || outcome?.kind === 'needsFinalize');
    this.reframeBtn.disabled = sending;
  }

  private async send(): Promise<void> {
    if (this.sending || this.choosing || this.stage !== 'three' || this.staleThree) return;
    const t = this.token;
    this.choosing = true;
    const saved = await this.tickSaved();
    if (!this.live(t)) return;
    this.choosing = false;
    if (!saved) {
      this.outcome = { kind: 'refused', text: TEXT.library.saveFirst, lines: [] };
      return this.drawThree();
    }
    if (!(await this.folder(t))) return;
    this.sending = true;
    this.outcome = null;
    this.said = '';
    this.offSaid?.();
    this.offSaid = this.bridge.onLibrarySaid((text) => {
      this.said = text;
      this.drawThree();
    });
    this.drawThree();
    let out: LibraryOutcome;
    try {
      out = await this.bridge.librarySave({ mode: this.mode, gamePicture: this.mode === 'designer' && this.gamePictureBox.checked });
    } catch (e) {
      out = { kind: 'refused', text: message(e), lines: [] };
    }
    this.sending = false;
    this.offSaid?.();
    this.offSaid = null;
    if (this.live(t)) {
      this.outcome = out;
      this.drawThree();
    }
    this.flush({ kind: 'sent', outcome: out });
  }

  /** Whether there is a hook folder to send through: main asks for one while none is set. False too when Finalize moved on meanwhile. */
  private async folder(t: number): Promise<boolean> {
    this.choosing = true;
    let r: { ready: boolean; text: string | null };
    try {
      r = await this.bridge.libraryFolder();
    } catch (e) {
      r = { ready: false, text: message(e) };
    }
    if (!this.live(t)) return false;
    this.choosing = false;
    if (this.stage !== 'three' || this.staleThree) return false;
    if (r.ready) {
      if (r.text !== null) this.deps.status(r.text, 'warning');
      return true;
    }
    this.outcome = { kind: 'refused', text: r.text ?? TEXT.launch.noFolder, lines: [] };
    this.drawThree();
    return false;
  }

  // ------------------------------------------------------------------ the stages shown

  private showStage(): void {
    this.stageOne.hidden = this.stage !== 'one';
    this.stageTwo.hidden = this.stage !== 'two';
    this.stageThree.hidden = this.stage !== 'three';
    if (this.stage === 'two') this.drawTwo();
  }
}

/** Mounts Finalize into `deps.parent`, hidden until opened. */
export function mountFinalize(deps: FinalizeDeps): FinalizePart {
  return new Part(deps);
}
