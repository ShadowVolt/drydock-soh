// SPDX-License-Identifier: MIT
// The top of the Launch column: whether the ship is ready, in one line, then a line for each cause: what stops the ship, what goes
// wrong in play, what only looks wrong, and the details on asking. An open line has what one would notice, what to do, its places
// one by one, what Drydock can mend, the tab to do it by hand on, and Ignore. What is ignored stands folded at the end, each with
// its way back. While a newer check runs the lines stay, dimmed.
import * as api from '@drydock-soh/core/api';
import { withKeys } from '../../shared/keys';
import type { JobOf } from '../../shared/layout';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';
import type { TabId, WorkspaceContext } from '../workspaces';
import type { Problems, ModDiagnostic } from './problems';
import { causeKey, clickedKey, placeMark, rowBadges, type CauseRow, type IgnoredRow } from './problem-list';
import { causeWhere, causeWords, placeParts, problemText } from './problem-text';

/** Where a cause is worked on by hand. */
const TAB: Readonly<Record<api.ProblemCause['area'], TabId>> = { shape: 'model', rooms: 'interior', look: 'surface', systems: 'systems' };
const TAB_NAME: Readonly<Record<api.ProblemCause['area'], string>> = { shape: TEXT.page.modelTab, rooms: TEXT.interior.tab, look: TEXT.surface.tab, systems: TEXT.systems.tab };

/** The causes worked on in another half of their tab than the rest of their topic. */
const SYSTEMS_SHIP: ReadonlySet<string> = new Set(['name-blank', 'name-invalid', 'hull-unstreamlined', 'starship-no-ftl']);
const ROOMS_LAYOUT: ReadonlySet<string> = new Set(['no-hull-doors', 'no-walk-exit', 'ladder-points-down', 'weightless-climb', 'lift-no-backup']);
const ROOMS_FURNISH: ReadonlySet<string> = new Set([
  'kit-unlit', 'room-turned-unlit', 'room-dark-ceiling', 'pieces-cross', 'wall-gap', 'face-turned', 'launcher-exit-inside', 'launcher-door-shared', 'runway-no-spot', 'parking-not-in-room',
  'no-captain-berth', 'no-officer-berth', 'crew-berths-short', 'troop-berths-short', 'too-many-citizen-posts', 'too-many-troop-posts', 'too-many-livestock-posts', 'livestock-posts-random',
]);

/** The half of Systems, or the job of Interior, that has what mends a cause; Surface's Materials have it for every look. */
export function halfOf(c: Pick<api.ProblemCause, 'id' | 'area' | 'topic'>): { tab: 'systems'; job: JobOf<'systems'> } | { tab: 'interior'; job: JobOf<'interior'> } | { tab: 'surface'; job: JobOf<'surface'> } | null {
  if (c.area === 'systems') return { tab: 'systems', job: SYSTEMS_SHIP.has(c.id) ? 'ship' : 'volumes' };
  if (c.area === 'look') return { tab: 'surface', job: 'materials' };
  if (c.area !== 'rooms') return null;
  // Stations, berths and storage are put in under Furnish, and so is an operator set right; paths are Crew's, the rest of a room is Layout's.
  if (ROOMS_LAYOUT.has(c.id)) return { tab: 'interior', job: 'layout' };
  if (c.topic === 'systems' || c.id.startsWith('operator-') || ROOMS_FURNISH.has(c.id)) return { tab: 'interior', job: 'furnish' };
  return { tab: 'interior', job: c.topic === 'crew' ? 'crew' : 'layout' };
}

export class ProblemsPanel {
  readonly element = el('section');
  private readonly verdict = el('h2', 'counts');
  private readonly state = el('span', 'state');
  private readonly failed = el('p', 'failed');
  private readonly list = el('div', 'rows');
  private readonly fine = el('p', 'message');
  /** What a press on each control shown now does, by its key, for the panel's one click handler. */
  private shown = new Map<string, () => void>();
  /** The control under the last press, so a click whose control was made anew before the release still reaches it. */
  private pressed: string | null = null;
  private readonly offs: readonly (() => void)[];

  constructor(private readonly ctx: WorkspaceContext, private readonly problems: Problems) {
    this.element.id = 'checks';
    this.verdict.id = 'checks-counts';
    this.state.id = 'checks-state';
    this.failed.id = 'checks-failed';
    this.list.id = 'checks-list';
    this.fine.id = 'checks-fine';
    this.verdict.setAttribute('role', 'status');
    const head = el('div', 'head');
    head.append(this.verdict, this.state);
    this.element.append(head, this.failed, this.list, this.fine);

    const keyAt = (t: EventTarget | null): string | null => (t instanceof Element ? t.closest<HTMLElement>('[data-problem-key]')?.dataset.problemKey ?? null : null);
    this.element.addEventListener('pointerdown', (e) => {
      this.pressed = keyAt(e.target);
    });
    this.element.addEventListener('click', (e) => {
      const key = clickedKey(keyAt(e.target), this.pressed);
      this.pressed = null;
      if (key !== null) this.shown.get(key)?.();
    });
    this.element.addEventListener('keydown', (e) => this.key(e));
    this.offs = [
      problems.onChange(() => this.render()),
      // The words name parts by number only while the game's parts show.
      ctx.gameParts?.onChange(() => this.render()) ?? (() => undefined),
    ];
    this.render();
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.element.remove();
  }

  /** Opens the cause with this key and brings it into sight: Finalize's list leads here. */
  showCause(key: string): void {
    if (this.problems.opened?.key !== key) this.problems.open(key);
    const line = this.lineOf(key);
    line?.scrollIntoView({ block: 'nearest' });
    line?.focus({ preventScroll: true });
  }

  private lineOf(key: string): HTMLElement | null {
    return this.element.querySelector<HTMLElement>(`[data-problem-key="${CSS.escape(key)}"]`);
  }

  /** Draws the newest result; the control in use keeps the focus. */
  private render(): void {
    const { checks: c, list: v, details } = this.problems;
    this.shown = new Map();
    const focused = (document.activeElement as HTMLElement | null)?.dataset?.problemKey ?? null;
    const t = TEXT.causes;
    const verdict = !v ? (c.failed === null ? TEXT.launch.checking : '') : v.ready === 'yes' ? t.ready : v.ready === 'no' ? t.notReady(v.stops) : t.unsure;
    if (this.verdict.textContent !== verdict) this.verdict.textContent = verdict;
    this.verdict.dataset.ready = v?.ready ?? '';
    this.state.textContent = v && c.updating ? TEXT.checks.updating : '';
    this.element.classList.toggle('updating', c.updating);
    this.failed.hidden = c.failed === null;
    this.failed.textContent = c.failed === null ? '' : TEXT.checks.failed(c.failed);

    const out: HTMLElement[] = [];
    for (const g of v?.groups ?? []) out.push(this.heading(g.weight, t.groups[g.weight]), ...g.rows.map((r) => this.cause(r)));
    // What couldn't be checked matters where it could stop the ship; the rest is a detail.
    const unchecked = (blocks: boolean): HTMLElement[] =>
      (v?.notChecked ?? []).filter((n) => n.blocksFinalize === blocks).map((n) => {
        const row = el('p', 'not-checked', `${TEXT.checks.notChecked}: ${n.reason}`);
        row.dataset.notChecked = n.id;
        for (const b of rowBadges({ isNew: false, blocksFinalize: n.blocksFinalize })) row.append(' ', el('span', `badge ${b.cls}`, b.text));
        return row;
      });
    out.push(...unchecked(true));
    const modDiags = this.problems.modDiagnostics ?? [];
    if (modDiags.length > 0) {
      out.push(this.modsHeading(), ...modDiags.map((d) => this.modDiagnosticRow(d)));
    }
    if (v) {
      const n = v.details.length + v.notChecked.filter((x) => !x.blocksFinalize).length;
      const fold = this.press('details', 'details', details ? t.hideDetails : n ? t.details(n) : TEXT.launch.details, () => this.problems.setDetails(!details));
      fold.id = 'checks-details';
      fold.setAttribute('aria-expanded', String(details));
      out.push(fold);
      if (details) out.push(this.heading('detail', t.groups.detail), ...v.details.map((r) => this.cause(r)), ...unchecked(false), this.shapeNotes());
    }
    if (v?.ignored.length) {
      const { ignoredShown } = this.problems;
      const fold = this.press('ignored', 'details', TEXT.launch.ignored(v.ignored.length), () => this.problems.setIgnoredShown(!ignoredShown));
      fold.id = 'checks-ignored';
      fold.setAttribute('aria-expanded', String(ignoredShown));
      out.push(fold);
      if (ignoredShown) out.push(...v.ignored.map((x) => this.ignoredRow(x)));
    }
    this.list.replaceChildren(...out);
    this.fine.hidden = !v?.fine.length;
    this.fine.textContent = v?.fine.length ? t.fine(v.fine.map((x) => t.topics[x] ?? x)) : '';
    if (focused !== null) this.lineOf(focused)?.focus({ preventScroll: true });
  }

  /** A group's heading, with the sign of its weight. */
  private heading(weight: api.ProblemWeight, text: string): HTMLElement {
    const h = el('h3', `weight ${weight}`);
    h.append(el('span', 'sev'), text);
    return h;
  }

  /** Heading for the `Mods` diagnostics group. */
  private modsHeading(): HTMLElement {
    const modDiags = this.problems.modDiagnostics ?? [];
    const hasError = modDiags.some((d) => d.severity === 'error');
    const hasWarn = modDiags.some((d) => d.severity === 'warning');
    const weight: api.ProblemWeight = hasError ? 'stops' : hasWarn ? 'breaks' : 'shows';
    const h = el('h3', `weight ${weight}`);
    h.dataset.group = 'mods';
    h.append(el('span', 'sev'), 'Mods');
    return h;
  }

  /** One diagnostic row inside the `Mods` group, with `Select Part` and optional quick-fix button. */
  private modDiagnosticRow(d: ModDiagnostic): HTMLElement {
    const weight: api.ProblemWeight = d.severity === 'error' ? 'stops' : d.severity === 'warning' ? 'breaks' : 'shows';
    const box = el('div', `cause ${weight} open`);
    box.dataset.modDiagnostic = d.kind;

    const head = el('div', 'line');
    head.append(
      el('span', 'title', d.title),
      el('span', `badge${d.severity === 'error' ? ' blocks' : ''}`, d.severity === 'error' ? 'Error' : d.severity === 'warning' ? 'Warning' : 'Info'),
    );
    box.append(head);

    const more = el('div', 'more');
    more.append(el('p', 'detail', d.detail));

    const actions = el('div', 'mend');
    if (d.partIds.length > 0) {
      const partId = d.partIds[0]!;
      actions.append(this.press(`${d.key}|select`, 'show', 'Select Part', () => this.problems.selectModPart?.(partId)));
    }
    if (d.quickFix) {
      const fixLabel = d.quickFix === 'paint-and-glow' ? 'Paint & Enable Glow' : 'Enable Glow';
      actions.append(this.press(`${d.key}|fix`, 'fix-all', fixLabel, () => void this.problems.applyModQuickFix?.(d)));
    }
    if (actions.children.length > 0) {
      more.append(actions);
    }

    box.append(more);
    return box;
  }

  private shapeNotes(): HTMLElement {
    const l = el('label', 'shape-notes');
    const box = el('input');
    box.type = 'checkbox';
    box.dataset.toggle = 'shape-notes';
    box.dataset.problemKey = 'shape-notes';
    box.checked = this.problems.shapeNotes;
    box.addEventListener('change', () => this.problems.setShapeNotes(box.checked));
    l.title = TEXT.checks.shapeNotesTip;
    l.append(box, ` ${TEXT.checks.shapeNotes}`);
    return l;
  }

  /** A button that keeps its press and its focus while the list is made anew under it. */
  private press(key: string, cls: string, text: string, act: () => void): HTMLButtonElement {
    const b = el('button', cls, text);
    b.type = 'button';
    b.dataset.problemKey = key;
    this.shown.set(key, act);
    return b;
  }

  /** A cause: its line and, open, all there is to say and do about it. */
  private cause(r: CauseRow): HTMLElement {
    const { cause: c, key } = r;
    const words = causeWords(c, r.problems[0]!.problem);
    const open = this.problems.opened?.key === key;
    const line = this.press(key, 'line', '', () => this.problems.open(key));
    line.setAttribute('aria-expanded', String(open));
    line.append(el('span', 'title', words.title));
    for (const b of rowBadges({ isNew: r.isNew, blocksFinalize: false })) line.append(el('span', `badge ${b.cls}`, b.text));
    if (r.problems.length > 1) line.append(el('span', 'places', TEXT.causes.places(r.problems.length)));
    const box = el('div', `cause ${c.weight}`);
    box.dataset.cause = c.id;
    box.append(line);
    if (!open) return box;
    box.classList.add('open');
    const more = el('div', 'more');
    more.append(el('p', 'play', words.play), el('p', 'fix', words.fix));
    const where = causeWhere(c, this.ctx.units());
    if (where) more.append(el('p', 'where', where));
    more.append(...this.places(r), ...this.actions(r));
    box.append(more);
    return box;
  }

  /** Something ignored: what it is, whether all of it or where, and the button that brings it back. */
  private ignoredRow(r: IgnoredRow): HTMLElement {
    const t = TEXT.launch;
    const { cause, kind, details } = r.ignored;
    const first = r.problems[0]!;
    const { title } = causeWords(cause, first);
    const { host } = this.ctx.session;
    const box = el('div', 'ignored');
    box.dataset.ignored = cause.id;
    const words = el('div', 'does');
    words.append(el('p', 'title', title));
    const where = kind ? t.ignoredKind(r.problems.length - details, details) : placeParts(host.design, host.companion, first) || causeWhere(cause, this.ctx.units());
    if (where) words.append(el('p', 'where', where));
    const back = this.press(r.key, 'bring-back', t.bringBack, () => void this.problems.bringBack(r).then((done) => done && this.keepFocus(causeKey(cause))));
    back.setAttribute('aria-label', `${t.bringBack}: ${title}`);
    box.append(words, back);
    return box;
  }

  /** The focus goes to this line, or to the fold of what is ignored, once the button that was pressed is gone. */
  private keepFocus(key: string): void {
    if (document.activeElement && document.activeElement !== document.body) return;
    (this.lineOf(key) ?? this.lineOf('ignored'))?.focus({ preventScroll: true });
  }

  /** The buttons that ignore the place looked at, and the whole kind; none for what stops the ship. */
  private ignores(r: CauseRow): HTMLElement[] {
    const t = TEXT.launch;
    const n = r.problems.length;
    const one = placeMark(r, this.problems.at);
    const buttons: HTMLElement[] = [];
    const add = (key: string, text: string, tip: string, all: boolean): void => {
      const b = this.press(`${r.key}|${key}`, key, text, () => void this.problems.ignore(all).then((done) => done && this.keepFocus(r.key)));
      b.title = tip;
      buttons.push(b);
    };
    // Findings about the same parts can't be told apart after an edit, so they go together, and the button says how many.
    if (one) add('ignore-one', n === 1 ? t.ignore : one.count > 1 ? t.ignoreThese(one.count) : t.ignoreThis, one.count > 1 ? t.ignoreTheseTip : t.ignoreTip, false);
    if (n > 1 && r.cause.ignore.all.length) add('ignore-all', t.ignoreAll, t.ignoreAllTip, true);
    if (!buttons.length) return [];
    const row = el('div', 'ignore');
    row.append(...buttons);
    return [row];
  }

  /** Previous and next place with the one looked at, and what the check says of that one. */
  private places(r: CauseRow): HTMLElement[] {
    const t = TEXT.launch;
    const n = r.problems.length;
    const { at } = this.problems;
    const nowhere = !r.cause.parts.length && !r.cause.points.length;
    const out: HTMLElement[] = [];
    if (n > 1) {
      const nav = el('div', 'nav');
      const tip = (b: HTMLElement, text: string): void => {
        b.title = withKeys(text, this.ctx.keymap());
      };
      const back = this.press(`${r.key}|back`, 'step', t.previous, () => this.problems.step(-1));
      const next = this.press(`${r.key}|next`, 'step', t.next, () => this.problems.step(1));
      tip(back, t.previousTip);
      tip(next, t.nextTip);
      nav.append(back, el('span', 'at', at === null ? TEXT.causes.places(n) : t.placeOf(at + 1, n)), next);
      if (!nowhere) nav.append(this.press(`${r.key}|show`, 'show', t.show, () => this.problems.again()));
      out.push(nav);
    } else if (!nowhere) {
      const nav = el('div', 'nav');
      nav.append(this.press(`${r.key}|show`, 'show', t.show, () => this.problems.again()));
      out.push(nav);
    }
    if (at === null) return out;
    const p = r.problems[at]!.problem;
    const words = problemText(p, this.ctx.gameParts?.shown() ?? false);
    const here = el('div', 'here');
    const parts = this.problems.where(r, at);
    if (parts) here.append(el('p', 'title', parts));
    here.append(el('p', 'detail', words.title));
    if (words.detail) here.append(el('p', 'detail', words.detail));
    out.push(here);
    return out;
  }

  /** What Drydock can mend, a line each, the tab to do it by hand on, and Ignore. */
  private actions(r: CauseRow): HTMLElement[] {
    const t = TEXT.launch;
    const n = r.problems.length;
    const { at } = this.problems;
    const out: HTMLElement[] = this.problems.remedies.map((m) => {
      const row = el('div', 'mend');
      row.append(el('span', 'does', m.at.length === n ? m.word : t.someOf(m.word, m.at.length, n)));
      const key = `${r.key}|fix ${m.by}`;
      const all = this.press(key, 'fix-all', n > 1 ? t.fixAll : t.fix, () => void this.problems.fix(m.by, true));
      all.setAttribute('aria-label', `${all.textContent}: ${m.word}`);
      if (n > 1 && at !== null && m.at.includes(at)) {
        const one = this.press(`${key} one`, 'fix-one', t.fixThis, () => void this.problems.fix(m.by, false));
        one.setAttribute('aria-label', `${t.fixThis}: ${m.word}`);
        row.append(one);
      }
      row.append(all);
      return row;
    });
    const { area } = r.cause;
    const byHand = (): void => {
      const half = halfOf(r.cause);
      // The half first, so the tab opens on it.
      if (half?.tab === 'systems') this.ctx.jobs.systems.set(half.job);
      else if (half?.tab === 'interior') this.ctx.jobs.interior.set(half.job);
      else if (half) this.ctx.jobs.surface.set(half.job);
      this.ctx.goTo(TAB[area]);
      // A panel is given its station in its own row, which shows for the one that is picked.
      if (r.cause.id !== 'service-panel-unassociated') return;
      this.problems.show();
      document.querySelector<HTMLSelectElement>('select[data-belongs]')?.focus();
    };
    out.push(this.press(`${r.key}|tab`, 'by-hand', t.openTab(TAB_NAME[area]), byHand), ...this.ignores(r));
    return out;
  }

  /** Up and Down go from cause to cause; Left and Right through the open one's places. Enter and Space are the button's own, and none of them the view's. */
  private key(e: KeyboardEvent): void {
    if (this.ctx.view.busy() || e.ctrlKey || e.altKey || e.metaKey) return; // a move, turn or resize takes every key
    const line = e.target instanceof Element ? e.target.closest<HTMLElement>('.line') : null;
    if (e.key === 'Enter' || e.key === ' ') {
      e.stopPropagation();
      return;
    }
    if (!line) return;
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      const lines = [...this.element.querySelectorAll<HTMLElement>('.line')];
      lines[lines.indexOf(line) + (e.key === 'ArrowUp' ? -1 : 1)]?.focus();
    } else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && this.problems.opened?.key === line.dataset.problemKey) this.problems.step(e.key === 'ArrowLeft' ? -1 : 1);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
}
