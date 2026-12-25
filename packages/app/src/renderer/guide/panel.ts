// SPDX-License-Identifier: MIT
// The guide panel at the side of the design page, on every workspace tab: the stages with their steps, the open step's
// words with facts of the design beside them, Next and Back, a tick, the user's own note, and the usage log's line. The
// user ticks; a fact never ticks or locks anything. The ticks are the design's own (setGuideStep, one undo step each).
//
// The open step is kept on this PC by the design's path (localStorage). The panel is built once, and each change fills
// in its parts, so the focus and a half-typed note stay where they are while the design changes.
import * as api from '@drydock-soh/core/api';
import { GUIDE_STAGES, GUIDE_STEP_IDS, NOTE_LIMIT, OPTIONAL_STEPS, isGuideStep, type GuideBridge, type GuideMove, type GuideNotes, type GuideStepId, type GuideStepWords } from '../../shared/guide';
import { withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { NO_USAGE, type UsageStatus } from '../../shared/usage';
import { onShownChecks } from '../checks/interior-checks';
import { noAnswer } from '../core-log';
import type { DocumentHost, DocumentSession } from '../document';
import { grouped } from '../status-budget';
import type { StatusFn } from '../status-message';
import { reportRefusal } from '../workspaces';
import { factsOf } from './facts';
import { endOf, figuresOf, firstOpenStep, neighbour, stageOf, STEP_FACTS, tickedIn, type DesignFacts, type FactKey } from './model';

export interface GuidePanelDeps {
  /** index.html's #guide; hidden while the panel is closed. */
  el: HTMLElement;
  bridge: GuideBridge;
  /** The tab's design; its host is another one after an open. */
  session: DocumentSession;
  keymap(): readonly Binding[];
  status: StatusFn;
  /** Whether the panel is open in new tabs (Settings.guidePanel). */
  open: { read(): boolean; save(on: boolean): void };
  /** The panel opened or closed: the page gives it its column. */
  shown(on: boolean): void;
  /** The open step changed: the page tells the document worker, for Claude's get_guide (WindowView.guideStep). */
  stepChanged(): void;
  /** Where the open step of each design is kept; localStorage when left out. */
  places?: Pick<Storage, 'getItem' | 'setItem'>;
}

/** The longest name of a log, as main keeps it (guide-ipc.ts). */
const LABEL_LIMIT = 80;
const PLACE_KEY = 'drydock.guide.step:';

const T = TEXT.guidePanel;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = '', text = ''): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text) e.textContent = text;
  return e;
}

function button(text: string, onClick: () => void, className = ''): HTMLButtonElement {
  const b = el('button', className, text);
  b.type = 'button';
  b.addEventListener('click', onClick);
  return b;
}

/** A button that can't be used stays focusable, so the keyboard doesn't lose its place. */
function able(b: HTMLElement, on: boolean): void {
  b.setAttribute('aria-disabled', String(!on));
}

/** A heading with the list under it. */
function listBlock(head: string): { box: HTMLElement; list: HTMLUListElement } {
  const box = el('section');
  const list = el('ul');
  box.append(el('h4', '', head), list);
  return { box, list };
}

interface Row {
  button: HTMLButtonElement;
  mark: HTMLElement;
  title: string;
}

/** The panel's parts, made once. */
interface Parts {
  all: HTMLButtonElement;
  stepView: HTMLElement;
  listView: HTMLElement;
  foot: HTMLElement;
  where: HTMLElement;
  title: HTMLElement;
  optional: HTMLElement;
  factsBox: HTMLElement;
  facts: HTMLElement;
  todo: { box: HTMLElement; list: HTMLUListElement };
  doneWhen: { box: HTMLElement; list: HTMLUListElement };
  places: { box: HTMLElement; list: HTMLUListElement };
  whyBox: HTMLElement;
  why: HTMLElement;
  tick: HTMLInputElement;
  tickHelp: HTMLElement;
  note: HTMLTextAreaElement;
  noteHelp: HTMLElement;
  log: Log;
  back: HTMLButtonElement;
  next: HTMLButtonElement;
  count: HTMLElement;
  stages: { count: HTMLElement; steps: readonly GuideStepId[] }[];
  rows: Map<GuideStepId, Row>;
}

interface Log {
  box: HTMLElement;
  summary: HTMLElement;
  line: HTMLElement;
  tokens: HTMLElement;
  about: HTMLElement;
  start: HTMLElement;
  label: HTMLInputElement;
  kept: HTMLElement;
  toggle: HTMLButtonElement;
}

export class GuidePanel {
  private parts: Parts | null = null;
  private isOpen = false;
  private listing = false;
  /** The step the design is at, shown or not; null until the panel has opened on this design. */
  private current: GuideStepId | null = null;
  private host: DocumentHost | null = null;
  private path: string | null = null;
  private offHost: () => void = () => undefined;
  private notes: GuideNotes | null = null;
  private notesFailed = false;
  private noteLoad = 0;
  private usage: UsageStatus = NO_USAGE;
  private usageLoad = 0;
  private ticking = false;

  constructor(readonly d: GuidePanelDeps) {}

  /** The open step, or null while the panel is closed or shows the list alone. */
  get step(): GuideStepId | null {
    return this.isOpen && !this.listing ? this.current : null;
  }

  /** Opens the panel where it was, at first at the first step without a tick; or closes it. */
  toggle(): void {
    if (this.isOpen) {
      this.hide();
      this.d.open.save(false);
    } else {
      this.show();
      this.parts?.title.focus();
      this.d.open.save(true);
    }
  }

  /** The page is up: shows the panel when the setting has it open. */
  start(): void {
    this.follow();
    this.d.session.onState(() => this.follow());
    // The interior's checks come after the host's own word, and the causes shown count them.
    onShownChecks(() => this.changed());
    this.d.bridge.onUsage((s) => {
      this.usageLoad++;
      this.usage = s;
      this.fillLog();
    });
    if (this.d.open.read()) this.show();
  }

  /** The keys or units changed. */
  refresh(): void {
    if (this.isOpen) this.render();
  }

  private show(): void {
    this.parts ??= this.build();
    this.follow();
    this.isOpen = true;
    this.listing = false;
    this.current ??= this.placeHere();
    this.d.shown(true);
    this.render();
    this.tell(null);
    this.load();
  }

  private hide(): void {
    const was = this.leaving(false);
    const inside = this.d.el.contains(document.activeElement);
    this.isOpen = false;
    if (inside) (document.activeElement as HTMLElement).blur();
    this.d.shown(false);
    this.tell(was);
  }

  /** Tells main and the document worker which step is open now. */
  private tell(was: GuideMove['was']): void {
    this.d.bridge.moved({ step: this.step, was });
    this.d.stepChanged();
  }

  /** The step that is open, as it is left. */
  private leaving(onward: boolean): GuideMove['was'] {
    const step = this.step;
    if (step === null) return null;
    const end = endOf(this.done().has(step), onward);
    try {
      return { step, end, figures: figuresOf(factsOf(this.d.session.host)) };
    } catch (err) {
      // A page whose core stopped: the panel still moves and closes, without figures.
      noAnswer("a design's figures for the guide", err);
      return null;
    }
  }

  /** To a step, or with null to the list of all of them. */
  private go(to: GuideStepId | null, onward = false): void {
    const was = this.leaving(onward);
    this.listing = to === null;
    if (to !== null) this.current = to;
    this.remember();
    this.render();
    this.d.el.scrollTop = 0;
    this.tell(was);
  }

  // -------------------------------------------------------------- the design

  private done(): ReadonlySet<string> {
    return api.guideStepsDone(this.d.session.host.companion);
  }

  private get places(): Pick<Storage, 'getItem' | 'setItem'> {
    return this.d.places ?? window.localStorage;
  }

  /** Where this design was left, else where one starts. */
  private placeHere(): GuideStepId {
    const kept = this.path === null ? null : this.places.getItem(PLACE_KEY + this.path);
    return isGuideStep(kept) ? kept : firstOpenStep(this.done());
  }

  private remember(): void {
    if (this.path === null || this.current === null) return;
    try {
      this.places.setItem(PLACE_KEY + this.path, this.current);
    } catch (err) {
      console.warn('the open step of the guide could not be kept', err);
    }
  }

  /**
   * Keeps up with the tab's design. Another host with the same file is the same design (its worker was started again);
   * another path on the same host is a first save or a Save As, which takes the open step along.
   */
  private follow(): void {
    const { host, path } = this.d.session;
    const hostChanged = host !== this.host;
    const old = this.path;
    const moved = path !== old;
    const another = hostChanged && !(path !== null && !moved);
    if (hostChanged) {
      this.offHost();
      const offChange = host.onChange(() => this.changed());
      const offChecks = host.onChecks(() => this.changed());
      this.offHost = () => (offChange(), offChecks());
    }
    const first = this.host === null;
    this.host = host;
    this.path = path;
    if (first) return;
    if (another) {
      this.notes = null;
      this.current = null;
      this.listing = false;
    } else if (moved) {
      // Saved under another name while the panel stayed closed: the place kept for the old file goes along too.
      const kept = this.current === null && old !== null ? this.places.getItem(PLACE_KEY + old) : null;
      if (isGuideStep(kept)) this.current = kept;
      this.remember();
    }
    if (!this.isOpen) return;
    if (another) this.current = this.placeHere();
    if (another || moved) {
      this.render();
      // Main learns the new file only after the page has taken it.
      window.setTimeout(() => this.load(), 0);
    } else if (hostChanged) this.changed();
    else this.fillTick();
    if (another) this.tell(null);
  }

  private changed(): void {
    if (!this.isOpen) return;
    this.fillList();
    this.fillTick();
    this.fillFacts();
  }

  private load(): void {
    const notes = ++this.noteLoad;
    this.d.bridge.notes().then(
      (n) => {
        if (notes !== this.noteLoad) return;
        this.notes = n;
        this.notesFailed = false;
        this.fillNote();
      },
      () => {
        if (notes !== this.noteLoad) return;
        this.notes = null;
        this.notesFailed = true;
        this.fillNote();
      },
    );
    const usage = ++this.usageLoad;
    this.d.bridge.usage().then(
      (s) => {
        if (usage !== this.usageLoad) return;
        this.usage = s;
        this.fillLog();
      },
      (e: unknown) => console.warn('the usage log could not be asked about', e),
    );
  }

  private async tick(on: boolean): Promise<void> {
    const step = this.current;
    if (step === null || this.ticking) return this.fillTick();
    this.ticking = true;
    try {
      await this.d.session.host.companionEdit(api.setGuideStep(step, on));
    } catch (e) {
      reportRefusal(e, this.d.status);
    } finally {
      this.ticking = false;
      this.changed();
    }
  }

  private typed(text: string): void {
    const step = this.current;
    if (step === null || this.notes === null) return;
    this.notes = { ...this.notes, [step]: text };
    // An answer asked for before this letter doesn't have it.
    this.noteLoad++;
    // Each letter goes to main, which writes once the typing rests: nothing is left here for a close to lose.
    this.d.bridge.setNote(step, text).catch(() => this.d.status(T.notesNotSaved, 'problem'));
  }

  private log(call: () => Promise<UsageStatus>): void {
    call().then(
      (s) => {
        this.usageLoad++;
        this.usage = s;
        this.fillLog();
      },
      (e: unknown) => reportRefusal(e, this.d.status),
    );
  }

  // -------------------------------------------------------------- the page

  private build(): Parts {
    const root = this.d.el;
    root.setAttribute('aria-labelledby', 'guide-title');

    const head = el('header', 'guide-head');
    const heading = el('h2', '', T.title);
    heading.id = 'guide-title';
    const all = button(T.allSteps, () => this.go(this.listing ? this.current : null));
    const close = button('✕', () => this.toggle(), 'guide-close');
    close.title = T.closeLabel;
    close.setAttribute('aria-label', T.closeLabel);
    head.append(heading, all, close);

    const stepView = el('div', 'guide-body');
    const where = el('p', 'guide-dim');
    where.setAttribute('aria-live', 'polite');
    const title = el('h3');
    title.id = 'guide-step-title';
    title.tabIndex = -1;
    const optional = el('p', 'guide-dim', T.optionalNote);
    const factsBox = el('section', 'guide-facts');
    const facts = el('dl');
    factsBox.append(el('h4', '', T.facts), facts);
    const todo = listBlock(T.todo);
    const doneWhen = listBlock(T.doneWhen);
    const places = listBlock(T.where);
    const whyBox = el('section');
    const why = el('p');
    whyBox.append(el('h4', '', T.why), why);

    const tickRow = el('label', 'guide-tick');
    const tick = el('input');
    tick.type = 'checkbox';
    tick.setAttribute('aria-describedby', 'guide-tick-help');
    tick.addEventListener('click', (e) => {
      if (tick.getAttribute('aria-disabled') === 'true') e.preventDefault();
    });
    tick.addEventListener('change', () => void this.tick(tick.checked));
    tickRow.append(tick, el('span', '', T.done));
    const tickHelp = el('p', 'guide-dim');
    tickHelp.id = 'guide-tick-help';

    const noteHead = el('h4');
    const noteLabel = el('label', '', T.note);
    noteLabel.htmlFor = 'guide-note';
    noteHead.append(noteLabel);
    const note = el('textarea');
    note.id = 'guide-note';
    note.rows = 4;
    note.maxLength = NOTE_LIMIT;
    note.setAttribute('aria-describedby', 'guide-note-help');
    note.addEventListener('input', () => this.typed(note.value));
    const noteHelp = el('p', 'guide-dim');
    noteHelp.id = 'guide-note-help';

    const log = this.buildLog();
    stepView.append(where, title, optional, factsBox, todo.box, doneWhen.box, places.box, whyBox, tickRow, tickHelp, noteHead, note, noteHelp, log.box);

    const listView = el('div', 'guide-body');
    const count = el('p', 'guide-dim');
    listView.append(count);
    const rows = new Map<GuideStepId, Row>();
    const stages = GUIDE_STAGES.map((s) => {
      const h = el('h3', 'guide-stage');
      const n = el('span', 'guide-dim');
      h.append(el('span', '', TEXT.guide.stages[s.id]), n);
      const list = el('ol');
      for (const id of s.steps) {
        const b = button('', () => {
          this.go(id);
          this.parts?.title.focus();
        });
        const mark = el('span', 'guide-mark');
        mark.setAttribute('aria-hidden', 'true');
        const name = TEXT.guide.steps[id].title;
        b.append(mark, el('span', 'guide-name', name));
        if (OPTIONAL_STEPS.has(id)) b.append(el('span', 'guide-dim', T.optional));
        const li = el('li');
        li.append(b);
        list.append(li);
        rows.set(id, { button: b, mark, title: name });
      }
      listView.append(h, list);
      return { count: n, steps: s.steps };
    });

    const foot = el('footer', 'guide-foot');
    const turn = (by: 1 | -1): void => {
      const to = this.current === null ? null : neighbour(this.current, by);
      if (to !== null) this.go(to, by === 1);
    };
    const back = button(T.back, () => turn(-1));
    const next = button(T.next, () => turn(1));
    foot.append(back, next);

    root.replaceChildren(head, stepView, listView, foot);
    root.addEventListener('keydown', (e) => this.key(e));
    return { all, stepView, listView, foot, where, title, optional, factsBox, facts, todo, doneWhen, places, whyBox, why, tick, tickHelp, note, noteHelp, log, back, next, count, stages, rows };
  }

  private buildLog(): Log {
    const L = T.log;
    const box = el('details', 'guide-log');
    const summary = el('summary');
    const about = el('p', 'guide-dim', L.about);
    const line = el('p');
    const tokens = el('p', 'guide-dim');
    const start = el('div', 'guide-row');
    const labelRow = el('label', '', L.label);
    const label = el('input');
    label.type = 'text';
    label.maxLength = LABEL_LIMIT;
    labelRow.append(label);
    start.append(labelRow, button(L.start, () => this.log(() => this.d.bridge.startBuild(label.value))));
    const kept = el('div', 'guide-buttons');
    const toggle = button('', () => this.log(() => this.d.bridge.setLogging(this.usage.state !== 'on')));
    kept.append(toggle, button(L.show, () => this.d.bridge.showLog()), button(L.remove, () => this.log(() => this.d.bridge.deleteLog())));
    box.append(summary, line, tokens, start, kept, about);
    return { box, summary, line, tokens, about, start, label, kept, toggle };
  }

  /**
   * Keys pressed in the panel stay in it: the app's own shortcuts would take Tab (edit mode), Space and letters. Chords
   * with Ctrl, Alt or Meta and the F keys are still the window's.
   */
  private key(e: KeyboardEvent): void {
    if (document.body.hasAttribute('data-preview')) return;
    if (e.ctrlKey || e.metaKey || e.altKey || /^F\d+$/.test(e.code)) return;
    if (e.code === 'Escape') {
      if (e.target instanceof HTMLTextAreaElement || (e.target instanceof HTMLInputElement && e.target.type === 'text')) {
        e.stopPropagation();
        this.parts?.title.focus();
      } else if (this.listing) {
        e.stopPropagation();
        this.go(this.current);
        this.parts?.all.focus();
      }
      return;
    }
    e.stopPropagation();
  }

  private render(): void {
    const p = this.parts;
    if (!p) return;
    p.stepView.hidden = this.listing;
    p.foot.hidden = this.listing;
    p.listView.hidden = !this.listing;
    p.all.setAttribute('aria-pressed', String(this.listing));
    this.fillList();
    const step = this.current;
    if (step === null) return;
    const words: GuideStepWords = TEXT.guide.steps[step];
    const keymap = this.d.keymap();
    const items = (into: HTMLUListElement, lines: readonly string[]): void => into.replaceChildren(...lines.map((l) => el('li', '', withKeys(l, keymap))));
    p.where.textContent = T.stepOf(TEXT.guide.stages[stageOf(step)], GUIDE_STEP_IDS.indexOf(step) + 1, GUIDE_STEP_IDS.length);
    p.title.textContent = words.title;
    p.optional.hidden = !OPTIONAL_STEPS.has(step);
    items(p.todo.list, words.todo);
    items(p.doneWhen.list, words.doneWhen);
    items(p.places.list, words.where);
    p.whyBox.hidden = !words.why;
    p.why.textContent = words.why ? withKeys(words.why, keymap) : '';
    able(p.back, neighbour(step, -1) !== null);
    able(p.next, neighbour(step, 1) !== null);
    this.fillFacts();
    this.fillTick();
    this.fillNote();
    this.fillLog();
  }

  private fillList(): void {
    const p = this.parts;
    if (!p) return;
    const done = this.done();
    p.count.textContent = T.ticked(tickedIn(GUIDE_STEP_IDS, done), GUIDE_STEP_IDS.length);
    for (const s of p.stages) s.count.textContent = T.stageTicked(tickedIn(s.steps, done), s.steps.length);
    for (const [id, row] of p.rows) {
      const ticked = done.has(id);
      row.mark.textContent = ticked ? '✓' : '';
      row.button.setAttribute('aria-label', [row.title, ...(ticked ? [T.doneMark] : []), ...(OPTIONAL_STEPS.has(id) ? [T.optional] : [])].join(', '));
      if (id === this.current) row.button.setAttribute('aria-current', 'step');
      else row.button.removeAttribute('aria-current');
    }
  }

  private fillTick(): void {
    const p = this.parts;
    if (!p || this.current === null) return;
    const why = this.d.session.viewStopped ? T.viewStopped : this.d.session.companionLost ? T.cantTick : null;
    p.tick.checked = this.done().has(this.current);
    able(p.tick, why === null);
    p.tickHelp.textContent = why ?? T.doneHelp;
  }

  private fillFacts(): void {
    const p = this.parts;
    if (!p || this.current === null) return;
    const keys = STEP_FACTS[this.current] ?? [];
    p.factsBox.hidden = keys.length === 0;
    if (!keys.length) return p.facts.replaceChildren();
    const f = factsOf(this.d.session.host);
    p.facts.replaceChildren(...keys.flatMap((k) => [el('dt', '', T.fact[k]), el('dd', '', factText(k, f))]));
  }

  private fillNote(): void {
    const p = this.parts;
    if (!p || this.current === null) return;
    const text = this.notes?.[this.current] ?? '';
    // Set only when it differs, so the caret stays where the user has it.
    if (p.note.value !== text) p.note.value = text;
    p.note.readOnly = this.notes === null;
    p.noteHelp.textContent = this.notesFailed ? T.notesUnreadable : this.path === null ? T.noteUnsaved : T.noteKept;
  }

  private fillLog(): void {
    const log = this.parts?.log;
    if (!log) return;
    const L = T.log;
    const u = this.usage;
    log.summary.textContent = `${L.title}: ${u.state === 'on' ? L.stateOn : u.state === 'off' ? L.stateOff : L.stateNone}`;
    const since = u.since === null ? '' : new Date(u.since).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
    log.line.textContent = u.state === 'none' ? '' : (u.state === 'on' ? L.running : L.paused)(u.label, since);
    log.line.hidden = u.state === 'none';
    const n = (v: number | null): string => (v === null ? L.unknown : grouped(v));
    log.tokens.textContent = u.tokens ? L.tokens(n(u.tokens.input), n(u.tokens.output), n(u.tokens.cacheRead), n(u.tokens.cacheWrite)) : '';
    log.tokens.hidden = u.tokens === null;
    log.start.hidden = u.state !== 'none';
    log.kept.hidden = u.state === 'none';
    log.toggle.textContent = u.state === 'on' ? L.turnOff : L.turnOn;
  }
}

function factText(k: FactKey, f: DesignFacts): string {
  if (k === 'problems') return f.stops === null || f.breaks === null ? T.notKnown : T.problemCount(f.stops, f.breaks);
  const v = f[k];
  if (v === null) return T.notKnown;
  if (k === 'memory') return T.percent(String(v));
  if (k === 'volume') return T.cubicMeters(grouped(v));
  return grouped(v);
}
