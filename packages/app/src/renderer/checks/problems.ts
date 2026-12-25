// SPDX-License-Identifier: MIT
// What is wrong with the open design, followed for as long as the page lives, and where the user is in it: the cause that is open,
// the place looked at, its marker. The Launch tab draws it (problems-panel.ts), F8 walks through it on every tab. It lists no
// problem by itself: core finds them, the document worker adds the interior's, and problem-list.ts has the rules.
import * as api from '@drydock-soh/core/api';
import type { InteriorProblem } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { ChecksState, DocumentHost } from '../document';
import { onPageStart } from '../frame/page-parts';
import { Follower } from '../interior/follow';
import { reportRefusal, type WorkspaceContext } from '../workspaces';
import { followInterior, ignoredChanged, onShownChecks, shownCauses, shownChecks } from './interior-checks';
import { asksInterior, causeRemedies, interiorByKey, mend, type CauseRemedy } from './mends';
import { causeRows, jumpTarget, nextIn, placeMark, placeNow, type CauseRow, type CauseView, type IgnoredRow } from './problem-list';
import { causeWords, placeParts } from './problem-text';

export class Problems {
  /** The newest result, with the interior in it; `list` is null before the first. */
  checks: ChecksState;
  list: CauseView | null = null;
  /** Whether the details are unfolded, and whether the shape is checked too. */
  details = false;
  /** Whether what the user ignores is unfolded. */
  ignoredShown = false;
  shapeNotes = false;

  private host: DocumentHost;
  private offHost: () => void = () => undefined;
  /** The check result the interior was last asked for. */
  private asked: ChecksState['result'] = null;
  private openKey: string | null = null;
  private place: { key: string; at: number } | null = null;
  /** Where the next step goes when the place looked at is gone (mended): what took its place. */
  private resume = { row: 0, at: 0 };
  /** The points marked, as text; null while nothing of this list is. */
  private marked: string | null = null;
  private interior: ReadonlyMap<string, InteriorProblem> = new Map();
  private fixing = false;
  /** What the user ignores, as the list was made with it. */
  private ignored: api.Companion['ignored'];
  private readonly mends: Follower<'rooms'>;
  private readonly told = new Set<() => void>();

  constructor(private readonly ctx: WorkspaceContext) {
    this.host = ctx.session.host;
    this.checks = shownChecks(this.host);
    this.mends = new Follower<'rooms'>({
      host: () => ctx.session.host,
      // Only while an open cause has a mend the interior knows: the answer costs a look at every room.
      ask: () => (this.opened?.problems.some(asksInterior) ? { kind: 'rooms' } : null),
      got: (view) => {
        this.interior = interiorByKey(view.problems);
        this.tell();
      },
    });
    this.follow();
    onShownChecks(() => this.refresh());
    ctx.session.onState(() => {
      if (ctx.session.host !== this.host) this.follow();
    });
  }

  /** Calls `fn` after anything here changed; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  /** The cause that is open, or null. */
  get opened(): CauseRow | null {
    return this.openKey === null ? null : (this.rows(true).find((r) => r.key === this.openKey) ?? null);
  }

  /** The place looked at, by its number in the open cause; null while the cause is looked at as a whole. */
  get at(): number | null {
    const row = this.opened;
    return row && this.place ? placeNow(row.problems, this.place) : null;
  }

  /** What Drydock can mend of the open cause. */
  get remedies(): readonly CauseRemedy[] {
    return causeRemedies(this.opened?.problems ?? [], this.interior, this.host.design);
  }

  /** Opens a cause and looks at all of it; null, or the one that is open, closes it and takes its markers away. */
  open(key: string | null): void {
    if (this.ctx.view.busy()) return;
    const row = key === null || key === this.openKey ? null : this.rows(true).find((r) => r.key === key);
    this.place = null;
    if (!row) {
      this.openKey = null;
      this.mark([]);
      this.tell();
      return;
    }
    if (row.problems.length === 1) return this.goTo(row, 0);
    this.enter(row, 0);
    this.look(row.cause.parts, row.cause.points);
  }

  /** The next or previous place of the open cause, round and round. */
  step(by: 1 | -1): void {
    const row = this.opened;
    if (!row || this.ctx.view.busy()) return;
    this.goTo(row, nextIn(row.problems.length, this.at, this.resume.at, by));
  }

  /** Looks at the place looked at, or the first one: its part is picked then, for what is done with a pick. */
  show(): void {
    const row = this.opened;
    if (row && !this.ctx.view.busy()) this.goTo(row, this.at ?? 0);
  }

  /** The place looked at once more, after the camera was moved. */
  again(): void {
    const row = this.opened;
    if (!row || this.ctx.view.busy()) return;
    const { at } = this;
    if (at === null) this.look(row.cause.parts, row.cause.points);
    else this.goTo(row, at);
  }

  /** Next Problem and Previous Problem: from place to place through every cause but the details, on whatever tab. */
  walk(by: 1 | -1): void {
    const rows = this.rows(false);
    if (!rows.length || this.ctx.view.busy()) return;
    let n = rows.findIndex((r) => r.key === this.openKey);
    const from = n < 0 ? null : this.at;
    let at: number;
    if (n < 0) {
      n = nextIn(rows.length, null, this.resume.row, by);
      at = by > 0 ? 0 : rows[n]!.problems.length - 1;
    } else {
      const to = from === null ? nextIn(rows[n]!.problems.length, null, this.resume.at, by) : from + by;
      if (to >= 0 && to < rows[n]!.problems.length) at = to;
      else {
        n = nextIn(rows.length, n, n, by);
        at = by > 0 ? 0 : rows[n]!.problems.length - 1;
      }
    }
    const row = rows[n]!;
    this.goTo(row, at, TEXT.launch.at(causeWords(row.cause, row.problems[0]!.problem).title, this.where(row, at), at + 1, row.problems.length));
  }

  /** The parts at place `at` of a cause, in words; '' for what is about no part. */
  where(row: CauseRow, at: number): string {
    return placeParts(this.host.design, this.host.companion, row.problems[at]!.problem);
  }

  /** Whether there is anything to walk through; a sentence when not. */
  walks(): true | string {
    return this.rows(false).length ? true : this.list ? TEXT.launch.nothing : TEXT.launch.checking;
  }

  /** Mends the place looked at, or every place the remedy can. One undo step. */
  async fix(by: string, all: boolean): Promise<void> {
    const row = this.opened;
    const r = this.remedies.find((x) => x.by === by);
    if (!row || !r || this.fixing || this.ctx.view.busy()) return;
    const { at } = this;
    const which = all ? r.at : r.at.filter((i) => i === at);
    if (!which.length) return;
    this.fixing = true;
    try {
      await mend(this.ctx, r, which.map((i) => row.problems[i]!));
    } finally {
      this.fixing = false;
    }
  }

  /** Ignores the place looked at (or the cause's only one), or the whole kind on this ship. One undo step. */
  async ignore(all: boolean): Promise<boolean> {
    const row = this.opened;
    if (!row) return false;
    const one = placeMark(row, this.at);
    const marks = all ? row.cause.ignore.all : one ? [one] : [];
    if (!(await this.setIgnored(marks, true))) return false;
    this.ctx.status(TEXT.launch.nowIgnored);
    return true;
  }

  /** Has an ignored kind or place shown again. One undo step. */
  bringBack(row: IgnoredRow): Promise<boolean> {
    return this.setIgnored(row.ignored.marks, false);
  }

  private async setIgnored(marks: readonly api.IgnoreMark[], on: boolean): Promise<boolean> {
    if (!marks.length || this.fixing || this.ctx.view.busy()) return false;
    this.fixing = true;
    try {
      await this.host.companionEdit(api.setIgnored(marks, on));
      return true;
    } catch (e) {
      reportRefusal(e, this.ctx.status);
      return false;
    } finally {
      this.fixing = false;
    }
  }

  setIgnoredShown(on: boolean): void {
    this.ignoredShown = on;
    this.tell();
  }

  setDetails(on: boolean): void {
    this.details = on;
    this.tell();
  }

  setShapeNotes(on: boolean): void {
    this.shapeNotes = on;
    this.host.setShapeNotes(on).catch((e: unknown) => this.ctx.status(e instanceof Error ? e.message : String(e), 'problem'));
    this.tell();
  }

  private rows(details: boolean): readonly CauseRow[] {
    return [...(this.list?.groups.flatMap((g) => g.rows) ?? []), ...(details ? (this.list?.details ?? []) : [])];
  }

  private follow(): void {
    const first = this.asked === null && this.list === null;
    this.offHost();
    this.host = this.ctx.session.host;
    const h = this.host;
    const offChange = h.onChange(() => {
      // At once, on every tab that shows or counts them: the check of this step comes later.
      if (h.companion.ignored !== this.ignored) ignoredChanged();
    });
    const offChecks = h.onChecks(() => {
      if (h.checks.result !== this.asked) {
        this.asked = h.checks.result;
        followInterior(() => this.ctx.session.host);
      }
      this.refresh();
    });
    this.offHost = () => {
      offChange();
      offChecks();
    };
    this.asked = h.checks.result;
    // A new design: the view drops its markers itself; the switch is carried over to the new design's checks.
    this.openKey = null;
    this.place = null;
    this.marked = null;
    this.resume = { row: 0, at: 0 };
    this.interior = new Map();
    followInterior(() => this.ctx.session.host);
    if (!first && this.shapeNotes) h.setShapeNotes(true).catch((e: unknown) => this.ctx.status(e instanceof Error ? e.message : String(e), 'problem'));
    this.refresh();
  }

  /** Reads the newest result. While a newer one is on its way, what is open and marked stays. */
  private refresh(): void {
    this.checks = shownChecks(this.host);
    this.list = causeRows(this.checks, shownCauses(this.host));
    const { ignored } = this.host.companion;
    if (this.list && (!this.checks.updating || ignored !== this.ignored)) this.settle();
    this.ignored = ignored;
    this.mends.changed();
    this.tell();
  }

  /** What is open and marked follows the new list: a cause stays while its places come and go. */
  private settle(): void {
    if (this.openKey === null) return;
    const row = this.opened;
    if (!row) {
      this.openKey = null;
      this.place = null;
      this.mark([]);
      return;
    }
    const { at } = this;
    if (at === null) this.place = null;
    if (this.marked !== null) this.mark(at === null ? row.cause.points : (row.problems[at]!.problem.points ?? []));
  }

  private enter(row: CauseRow, at: number): void {
    this.openKey = row.key;
    this.resume = { row: Math.max(0, this.rows(false).findIndex((r) => r.key === row.key)), at };
    this.mends.changed();
  }

  private goTo(row: CauseRow, at: number, said = ''): void {
    const p = row.problems[at]!;
    this.place = { key: p.key, at };
    this.enter(row, at);
    this.look(p.problem.parts, p.problem.points ?? [], said);
  }

  /** Marks `points`. The view may have dropped them since (Esc): the same ones aren't put back by a new check. */
  private mark(points: readonly api.Vec3[]): void {
    const real = points.filter((q) => q.every((v) => Number.isFinite(v)));
    const now = real.length ? JSON.stringify(real) : null;
    if (now === this.marked) return;
    this.marked = now;
    this.ctx.view.showMarkers(real);
  }

  /**
   * Looks at a place: its parts in the design now and drawn are selected (hidden and locked ones framed but not selected),
   * its points marked and the view framed on both; what was left out is said in the status bar after `said`. What is about the whole
   * ship moves nothing.
   */
  private look(parts: readonly number[], points: readonly api.Vec3[], said = ''): void {
    const { view, selection, status } = this.ctx;
    this.marked = null;
    if (!parts.length && !points.length) {
      view.showMarkers([]);
      status(said);
      this.tell();
      return;
    }
    const d = this.host.design;
    const local = view.shown.local.ids;
    // A part of the game's side that is out of sight shows for as long as it is looked at; it can't be picked meanwhile.
    const peeked = view.shown.peek(parts);
    const flag = (id: number, test: (p: api.Part) => boolean): boolean => {
      const p = api.getPart(d, id);
      return p !== null && test(p);
    };
    const t = jumpTarget(
      { parts: [...parts], points: [...points] },
      (id) => api.getPart(d, id) !== null,
      (id) => view.scene.object(id) !== null,
      (ids) => view.scene.boxOf(ids),
      // Hidden and locked parts are framed but never selected: an edit on the selection must not reach them. Parts
      // outside local view are neither, and the status line names local view's key.
      { hidden: (id) => flag(id, api.isHidden), locked: (id) => flag(id, api.isLocked), outside: (id) => local !== null && !local.has(id), keymap: this.ctx.keymap() },
    );
    selection.set(t.select.filter((id) => !peeked.includes(id)));
    view.showMarkers([]);
    this.mark(t.points);
    if (t.frame) view.frameOn(t.frame);
    status([said, t.said, peeked.length ? TEXT.interior.problems.peeked : null].filter(Boolean).join(' ')); // after the selection, whose change clears the status message
    this.tell();
  }

  private tell(): void {
    for (const fn of [...this.told]) fn();
  }
}

let page: Problems | null = null;

/** The page's one list, there from the page's start (startPage). */
export function pageProblems(): Problems {
  if (!page) throw new Error('the problems are asked for before the page has started');
  return page;
}

// From the start and not from the tab's first showing: the number on the tab counts the interior's problems too.
onPageStart((ctx) => {
  const p = (page = new Problems(ctx));
  ctx.actions.register('problem.next', { available: () => p.walks(), run: () => p.walk(1) });
  ctx.actions.register('problem.previous', { available: () => p.walks(), run: () => p.walk(-1) });
});
