// SPDX-License-Identifier: MIT
// The sliders that share out a ship's hull: the hull volume and the quality the figures are worked out at, a slider for each
// system with what it gives, and under them the section Modules, with every module of the ship. While one is dragged, every row that
// changes shows from what to what, and goes on showing it until the next change.
//
// It knows no tab and no view: the Systems tab stands on it, and Preview puts it over the running ship. It works on the open
// design, follows it by itself, and makes every change there. Every number comes from the document worker (host.systems); a
// slider drag is one undo step (volume-rows.ts). Rows are updated in place, so scroll, focus and a half-typed field survive a
// new answer.
//
// Prior art: a synthesizer's panel, where every knob is in reach and holding Shift turns it finer.
import './systems.css';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { SystemsView } from '../../shared/doc-protocol';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { reportRefusal } from '../workspaces';
import { rowLabel } from '../view/picking';
import { rowOf } from '../view/part-rows';
import { orNull } from '../core-log';
import { el, setText, syncChildren } from './dom';
import { ModuleChoice } from './module-choice';
import { inListOrder, lackOf, moduleEdits, modulePlaces, partsOf, placeOf, type ForParts, type ModulePlace } from './module-places';
import { qualityField, type QualityField } from './quality-field';
import { changedLines, groupDigits, nothingGiven, readTyped, rowName, rowSays, sameFigures, VolumeDrag, volumeRows, type VolumeRow } from './volume-rows';

/** How long the pointer rests on a slider or a module before the preview is asked for; every move restarts the rest. */
export const PREVIEW_DELAY_MS = 100;
/** With Shift held a slider moves this many times finer. */
const FINE = 10;

export interface VolumeSlidersDeps {
  /** The open design; hostChanged() says that it is another one now. */
  host(): DocumentHost;
  readonly status: StatusFn;
  /** Called in place of making a module's change, where it costs something first: `change` makes it, and not calling it leaves all as it was. */
  beforeModule?(change: () => void): void;
  /** Goes to the ship's name, for a design without one. Left out, nothing is said of it. */
  toName?(): void;
}

/** What the figures are now, and what they were before the change on show (null: no change is). */
export type FiguresListener = (now: SystemsView, was: SystemsView | null) => void;

export const volumeSliders = (d: VolumeSlidersDeps): VolumeSliders => new VolumeSliders(d);

interface RowEls {
  readonly root: HTMLElement;
  readonly name: HTMLElement;
  readonly slider: HTMLInputElement;
  readonly field: HTMLInputElement;
  /** What it gives, or from what to what. */
  readonly figure: HTMLElement;
  /** The station a bay or FTL drive row sits on, when the design has several of its kind. */
  readonly where: HTMLElement;
  /** That its module is missing or doesn't fit, and the way to it. */
  readonly lack: HTMLButtonElement;
}

/** How the hull volume was counted, and what the file holds of it, in words. */
export function hullDetails(v: SystemsView): string[] {
  const t = TEXT.systems;
  const h = v.hull;
  const out: string[] = [];
  if (h.volume !== null && h.volume > 0) {
    // Which of the three estimates decides.
    out.push(h.oldPlan !== null ? t.byOldPlan : h.volume === h.voxels ? t.byGrid : h.volume === h.silhouettes ? t.byOutlines : t.byBox);
    if (h.box > 0) out.push(t.shareOfBox(String(Math.round((h.volume / h.box) * 100))));
    if (v.stored !== h.volume) out.push(t.storedDiffers(groupDigits(v.stored), groupDigits(h.volume)));
  }
  if (v.zeroParts.length) out.push(t.zeroParts(v.zeroParts.length));
  return out;
}

export class VolumeSliders {
  readonly element = el('div', 'volume-sliders sys');
  /** The report lines a change moves that no row shows (range, turn rate), and the checks it starts and clears. Hidden while empty. */
  readonly changes = el('div', 'preview sys');

  private readonly noName = el('button', 'no-name', TEXT.shipPage.noName);
  private readonly hullLines = el('div', 'hull-lines');
  private readonly qualityEl: QualityField;
  private readonly failedEl = el('p', 'failed');
  private readonly warning = el('div', 'warning');
  private readonly warnHead = el('p');
  private readonly gapList = el('div', 'gap-list');
  private readonly raiseMinBtn = el('button', 'raise-min');
  private readonly atMinNote = el('div', 'note');
  private readonly atMinText = el('span');
  private readonly starter = el('div', 'starter proposal');
  private readonly starterBtn = el('button', 'set-starter', TEXT.systems.starterSet);
  private readonly proposal = el('div', 'proposal');
  private readonly spareLine = el('p', 'spare');
  private readonly spareMove = el('p', 'spare-move');
  private readonly applyBtn = el('button', 'apply', TEXT.systems.apply);
  private readonly overFigures = el('p', 'over-figures');
  private readonly overWhy = el('p', 'over-why', TEXT.systems.overWhy);
  private readonly fitBtn = el('button', 'fit', TEXT.systems.fit);
  private readonly rowsEl = el('div', 'rows');
  private readonly noteLine = el('p', 'moved');
  private readonly modulesHead = el('h3', 'modules-head', TEXT.systems.modules);
  private readonly modulesEl = el('div', 'modules');

  private host: DocumentHost;
  private offHost: () => void;
  private readonly told = new Set<FiguresListener>();
  private readonly toldFailed = new Set<(why: string) => void>();
  private disposed = false;

  private now: SystemsView | null = null;
  private failed: string | null = null;
  /** Whether the numbers are shown at minimum quality (a comparison; nothing is saved). */
  private atMin = false;
  private asking = false;
  private again = false;

  private readonly rows = new Map<string, RowEls>();
  private shown: VolumeRow[] = [];
  private readonly choices = new Map<string, ModuleChoice>();
  /** The places of the design's modules. A drag moves none, so they are found again only between drags. */
  private places: readonly ModulePlace[] = [];
  private openPlace: string | null = null;
  private marked: ReadonlySet<string> = new Set();
  /** The parts picked in the view, which a module's choice is for first. */
  private picked: readonly number[] = [];
  /** A part was picked whose module is still to be brought into sight: once, as it is picked. */
  private goTo = false;

  private drag: VolumeDrag | null = null;
  private dragRow: HTMLElement | null = null;
  /** The pointer is down on a slider, so a move is part of a press that began there. */
  private held = false;
  /** A drag ended (Esc, a stale answer) with the pointer still down: moves start nothing until it is pressed again. */
  private blocked = false;

  /** The figures before the change on show. */
  private was: SystemsView | null = null;
  /** Changes of ours still being made: until they are, every answer belongs to the change on show. */
  private changing = 0;
  /** What the change left: figures that differ from it are another change's, and what was on show goes. */
  private left: SystemsView | null = null;

  /** Whether the whole report is open beside these sliders: it marks what a change moves itself. */
  private reported = false;

  private peek: SystemsView | null = null;
  private previewToken = 0;
  private previewBusy = false;
  private previewTimer: ReturnType<typeof setTimeout> | null = null;
  private previewWanted: readonly api.Edit[] | null = null;
  private previewing = false;

  constructor(private readonly d: VolumeSlidersDeps) {
    const t = TEXT.systems;
    for (const b of [this.noName, this.raiseMinBtn, this.starterBtn, this.applyBtn, this.fitBtn]) b.type = 'button';
    this.noName.hidden = true;
    this.noName.title = t.toNameTip;
    this.noName.addEventListener('click', () => d.toName?.());
    // The quality is kept beside the design; the design's own minimum quality, which is in the file, is another thing.
    this.qualityEl = qualityField('quality-input', t.quality, t.qualityTip, (q) => void this.setQuality(q), () => api.qualityOf(this.host.companion));
    this.failedEl.hidden = this.warning.hidden = this.atMinNote.hidden = this.starter.hidden = this.proposal.hidden = this.noteLine.hidden = this.changes.hidden = true;
    // The buttons of the warning and the proposals are made once and updated in place, so keyboard focus on one survives an update.
    const showMin = el('button', 'show-min', t.showAtMin);
    showMin.type = 'button';
    showMin.addEventListener('click', () => {
      this.atMin = true;
      this.refresh();
    });
    this.raiseMinBtn.title = t.raiseMinTip;
    this.raiseMinBtn.addEventListener('click', () => void this.setMinQuality(api.qualityOf(this.host.companion)));
    this.warning.append(this.warnHead, this.gapList, showMin, this.raiseMinBtn);
    const showChosen = el('button', 'show-chosen', t.showAtChosen);
    showChosen.type = 'button';
    showChosen.addEventListener('click', () => {
      this.atMin = false;
      this.refresh();
    });
    this.atMinNote.append(this.atMinText, showChosen);
    this.starterBtn.title = t.starterTip;
    this.starterBtn.addEventListener('click', () => void this.setStarter());
    this.starter.append(el('p', '', t.starterWhy), this.starterBtn);
    this.applyBtn.addEventListener('click', () => void this.change(t.label.apply, () => [api.fitVolumes()]));
    this.fitBtn.addEventListener('click', () => void this.change(t.label.fit, () => [api.fitVolumes()]));
    this.proposal.append(this.spareLine, this.spareMove, this.applyBtn, this.overFigures, this.overWhy, this.fitBtn);
    this.noteLine.setAttribute('role', 'status');
    this.element.append(
      this.noName, this.hullLines, this.qualityEl.element, this.failedEl, this.warning, this.atMinNote, this.starter, this.proposal,
      this.rowsEl, this.noteLine, this.modulesHead, this.modulesEl,
    );
    this.host = d.host();
    this.offHost = this.host.onChange(() => this.refresh());
    this.draw();
    this.refresh();
  }

  // ------------------------------------------------------------------ for whoever places it

  /** The figures now, null until the first answer. */
  get view(): SystemsView | null {
    return this.now;
  }

  /** The quality they are worked out at: the one chosen, or the design's minimum while that is compared. */
  quality(): number {
    return this.atMin && this.now ? this.now.minQuality : api.qualityOf(this.host.companion);
  }

  /** Calls `fn` with each new answer; the answer stops it. */
  onFigures(fn: FiguresListener): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }
  /** Calls `fn` when the numbers can't be worked out. */
  onFailed(fn: (why: string) => void): () => void {
    this.toldFailed.add(fn);
    return () => void this.toldFailed.delete(fn);
  }

  /** `host()` answers another design: the drag on the one before is let go (it finishes there), and nothing of it carries over. */
  hostChanged(): void {
    const host = this.d.host();
    if (host === this.host) return;
    this.releaseDrag();
    this.offHost();
    this.host = host;
    this.offHost = host.onChange(() => this.refresh());
    this.now = this.was = this.left = null;
    this.changing = 0;
    this.failed = null;
    this.atMin = false;
    this.openPlace = null;
    this.places = [];
    this.say('');
    this.clearPreview();
    this.draw();
    this.refresh();
  }

  /** Esc: a drag goes back to where it began, or an open list of modules closes. True when it took the key. */
  key(e: KeyboardEvent): boolean {
    if (e.code !== 'Escape') return false;
    if (this.drag !== null) {
      void this.drag.cancel().then(() => this.refresh());
      return true;
    }
    if (this.openPlace === null) return false;
    const at = this.openPlace;
    this.openPlace = null;
    this.clearPreview();
    this.draw();
    this.choices.get(at)?.focus();
    return true;
  }

  /** A slider is being dragged. */
  busy(): boolean {
    return this.drag !== null;
  }

  /** An undo waits for the drag's last request, so it takes back the newest step. */
  beforeUndo(): Promise<void> {
    return this.drag?.flush() ?? Promise.resolve();
  }

  /** These parts are picked: the rows that hold their modules are marked, and a choice there is for them alone at first. */
  mark(ids: readonly number[]): void {
    if (ids.join() !== this.picked.join()) this.goTo = ids.length > 0;
    this.picked = ids;
    this.marked = new Set(ids.map((id) => placeOf(this.host.design, id)).filter((x) => x !== null));
    this.drawModules();
  }

  dispose(): void {
    this.releaseDrag();
    this.disposed = true;
    if (this.previewTimer !== null) clearTimeout(this.previewTimer);
    this.previewTimer = null;
    this.offHost();
    this.told.clear();
    this.toldFailed.clear();
    this.element.remove();
    this.changes.remove();
  }

  /** The whole report is open, or shut again (the Systems tab's). */
  reportShows(open: boolean): void {
    this.reported = open;
    this.drawChanges();
  }

  // ------------------------------------------------------------------ asking the worker

  /** Asks for the figures at the quality shown; one request at a time, the newest state wins. */
  refresh(): void {
    if (this.disposed) return;
    if (this.asking) {
      this.again = true;
      return;
    }
    this.asking = true;
    const host = this.host;
    const mark = host.mark;
    const quality = this.quality();
    void host
      .systems(quality)
      .then(
        (a) => {
          if (this.disposed || host !== this.host) return;
          if (a.ok) this.take(a.view, host.mark === mark && quality === this.quality());
          else if ('refused' in a) this.fail(a.refused);
          // Stale: a step is on its way, and its change asks again.
        },
        (err: unknown) => {
          if (!this.disposed && host === this.host) this.fail(err instanceof Error ? err.message : String(err));
        },
      )
      .finally(() => {
        this.asking = false;
        if (this.disposed) return;
        if (this.again || this.host !== host || this.host.mark !== mark) {
          this.again = false;
          this.refresh();
        }
      });
  }

  /** A new answer; `newest` when nothing has changed since it was asked. */
  private take(v: SystemsView, newest: boolean): void {
    this.now = v;
    this.failed = null;
    if (this.was && this.changing === 0 && newest) {
      if (this.left === null) this.left = v;
      else if (!sameFigures(this.left, v)) this.was = this.left = null;
    }
    this.draw();
    for (const fn of [...this.told]) fn(v, this.was);
  }

  private fail(why: string): void {
    this.failed = why;
    this.draw();
    for (const fn of [...this.toldFailed]) fn(why);
  }

  // ------------------------------------------------------------------ acting

  /** From here on the rows show from what to what, against the figures of this moment. */
  private begin(): void {
    this.was = this.now;
    this.left = null;
    this.changing++;
    this.say('');
    this.clearPreview();
  }
  private end(): void {
    this.changing = Math.max(0, this.changing - 1);
    this.refresh();
  }

  /** Makes `edits` one step named `label`, refused in words in the status bar. The rows don't show it as a change of theirs. */
  async run(label: string, edits: () => readonly api.Edit[]): Promise<api.ChangeEvent | null> {
    try {
      return await this.host.edit(label, api.handEdits([...edits()], this.host.companion));
    } catch (err) {
      reportRefusal(err, this.d.status);
      return null;
    }
  }

  /** `run`, with what it changes on show in the rows. */
  private async change(label: string, edits: () => readonly api.Edit[]): Promise<api.ChangeEvent | null> {
    const host = this.host;
    this.begin();
    const c = await this.run(label, edits);
    if (host === this.host && !this.disposed) this.end();
    return c;
  }

  async setMinQuality(q: number): Promise<void> {
    await this.run(TEXT.systems.label.minQuality, () => [api.setDesignProperties({ props: { minQuality: q } })]);
    this.refresh();
  }

  private async setQuality(q: number): Promise<void> {
    try {
      await this.host.companionEdit(api.setQuality(q));
    } catch (err) {
      reportRefusal(err, this.d.status);
    }
    this.refresh();
  }

  /** The ship's first volumes: the worker finds what the checks ask for, and they are stored as one step. */
  private async setStarter(): Promise<void> {
    const host = this.host;
    this.starterBtn.disabled = true;
    try {
      const a = await host.systemsStarter();
      if (host !== this.host || this.disposed) return;
      if (!a.ok) {
        if ('refused' in a) this.d.status(a.refused, 'problem');
        return;
      }
      const made = await this.change(TEXT.systems.label.starter, () => [api.setVolumes(a.volumes, { rebalance: false })]);
      const t = TEXT.systems;
      if (made) this.d.status(a.short.length ? t.starterShort(a.short.join(', '), a.slow) : a.slow ? t.starterSlow : t.starterDone);
    } catch (err) {
      reportRefusal(err, this.d.status);
    } finally {
      this.starterBtn.disabled = false;
    }
  }

  private fitModule(p: ModulePlace, which: ForParts, m: api.ModuleInfo): void {
    const change = (): void => {
      const t = TEXT.systems;
      const parts = partsOf(p, which).length;
      this.openPlace = null;
      const host = this.host;
      void this.change(p.slot !== null ? t.label.module(p.name, m.name) : t.partModule.label(m.name, parts), () => moduleEdits(p, which, m.cid)).then((c) => {
        // A drive that has a module now and no volume yet says so.
        if (host === this.host && c?.notes?.length) this.say(c.notes.join(' '));
      });
      this.draw();
    };
    this.clearPreview();
    if (this.d.beforeModule) this.d.beforeModule(change);
    else change();
  }

  private say(text: string): void {
    setText(this.noteLine, text);
    this.noteLine.hidden = text === '';
  }

  private releaseDrag(): void {
    const drag = this.drag;
    this.drag = null;
    this.dragRow = null;
    void drag?.finish();
  }

  // ------------------------------------------------------------------ the preview at the pointer

  /** Shows in the rows what `edits` would change, once the pointer has rested; null: it left. Only the newest answer is shown, and a drag is never held up by one. */
  preview(edits: readonly api.Edit[] | null): void {
    if (edits === null) return this.clearPreview();
    if (this.changing > 0 || this.drag !== null || !this.now) return;
    this.previewWanted = edits;
    this.previewing = true;
    // Each ask makes the one before it out of date, whether it has been sent or not.
    this.previewToken++;
    // Asked only once the pointer rests: the worker can't set a report in progress aside, so one running as a drag
    // begins would hold up its first edit on a large design. A press inside the delay finds nothing asked.
    if (this.previewTimer !== null) clearTimeout(this.previewTimer);
    this.previewTimer = setTimeout(() => {
      this.previewTimer = null;
      this.sendPreview();
    }, PREVIEW_DELAY_MS);
  }

  private sendPreview(): void {
    if (this.drag !== null || !this.now || !this.previewWanted) return;
    // A rest that ends while an ask is running waits for it to answer (see below); it is never chained without a rest.
    if (this.previewBusy) return;
    this.previewBusy = true;
    const host = this.host;
    const wanted = this.previewWanted;
    this.previewWanted = null;
    const asked = this.previewToken;
    const go = async (): Promise<void> => {
      const a = await host.systems(this.quality(), wanted).catch(orNull("a preview's figures"));
      // An answer is shown only while it is the newest ask, for this design, with the pointer still there.
      if (!a?.ok || asked !== this.previewToken || host !== this.host || !this.previewing || this.disposed) return;
      this.peek = a.view;
      this.drawRows();
      this.drawChanges();
    };
    void go().finally(() => {
      this.previewBusy = false;
      // The pointer rested (its timer ran) while this ask was out: ask for where it rests now. Moves that restarted the
      // rest left a timer running, and that timer asks.
      if (this.previewWanted && this.previewTimer === null) this.sendPreview();
    });
  }

  private clearPreview(): void {
    if (this.previewTimer !== null) clearTimeout(this.previewTimer);
    this.previewTimer = null;
    this.previewToken++;
    this.previewWanted = null;
    this.previewing = false;
    if (this.peek) {
      this.peek = null;
      this.drawRows();
    }
    this.drawChanges();
  }

  /** The box beside the sliders: while the pointer rests on a choice or a change is being made, what it moves that no row shows. */
  private drawChanges(): void {
    const t = TEXT.systems;
    const now = this.peek ?? this.now;
    const was = this.peek ? this.now : this.changing > 0 && !this.reported ? this.was : null;
    if (!now || !was) {
      this.changes.hidden = true;
      this.changes.replaceChildren();
      return;
    }
    const say = { changed: t.previewChanged, added: t.previewAdded, gone: t.previewGone };
    const inRows = new Set(this.shown.map((r) => r.line).filter((x) => x !== null));
    const lines = changedLines(now.report, was.report, say, inRows);
    // A choice can start or clear checks as well: the worker says which, by title.
    lines.push(...(now.problems?.starts ?? []).map((x) => t.previewStarts(x)), ...(now.problems?.clears ?? []).map((x) => t.previewClears(x)));
    const none = lines.length === 0 && this.peek !== null && sameFigures(now, was);
    this.changes.hidden = lines.length === 0 && !none;
    this.changes.replaceChildren(el('h4', '', this.peek ? t.previewHead : t.changesHead), ...(none ? [el('p', 'message', t.previewNone)] : lines.map((l) => el('div', 'line', l))));
  }

  // ------------------------------------------------------------------ drawing

  private draw(): void {
    if (this.disposed) return;
    const t = TEXT.systems;
    const v = this.now;
    this.failedEl.hidden = this.failed === null;
    setText(this.failedEl, this.failed === null ? '' : t.failed(this.failed));
    const chosen = api.qualityOf(this.host.companion);
    this.qualityEl.show(chosen);
    if (!v) {
      this.hullLines.replaceChildren(el('p', 'message', this.failed === null ? t.working : ''));
      this.noName.hidden = this.warning.hidden = this.atMinNote.hidden = this.starter.hidden = this.proposal.hidden = this.modulesHead.hidden = true;
      this.rowsEl.replaceChildren();
      this.modulesEl.replaceChildren();
      this.rows.clear();
      this.choices.clear();
      this.shown = [];
      return;
    }
    this.noName.hidden = !this.d.toName || v.ship === null || v.ship.name !== '';
    // What minimum quality refuses while the chosen quality passes it.
    this.warning.hidden = v.gap.length === 0 || this.atMin;
    if (!this.warning.hidden) {
      setText(this.warnHead, t.gapHead(String(chosen), String(v.minQuality)));
      setText(this.raiseMinBtn, t.raiseMin(String(chosen)));
      this.gapList.replaceChildren(...v.gap.map((p) => Object.assign(el('div', 'gap-item', p.title), { title: p.detail })));
    }
    this.atMinNote.hidden = !this.atMin;
    if (this.atMin) setText(this.atMinText, t.shownAtMin(String(v.minQuality)));
    this.drawHull(v);
    this.drawProposal(v);
    if (this.drag === null) this.places = modulePlaces(this.host.design, v.modules);
    this.drawRows();
    this.drawChanges();
  }

  private drawHull(v: SystemsView): void {
    const t = TEXT.systems;
    const h = v.hull;
    if (h.volume === null || h.volume <= 0) {
      this.hullLines.replaceChildren(el('p', 'warn', h.volume === null ? t.notComputed : t.noHull));
      return;
    }
    const big = el('p', 'hull-volume');
    big.title = hullDetails(v).join('\n');
    big.append(el('span', 'hull-label', t.hullVolume), el('span', 'hull-figure', t.hullFigure(groupDigits(h.volume))));
    this.hullLines.replaceChildren(big);
  }

  /** A ship with nothing given out is offered its first volumes; spare volume shows where it would go, and volumes over the hull show both figures. Nothing is changed unasked. */
  private drawProposal(v: SystemsView): void {
    const t = TEXT.systems;
    const hull = v.hull.volume;
    this.starter.hidden = !nothingGiven(v);
    const mode = !this.starter.hidden || hull === null || hull <= 0 || v.total === hull || !v.fit ? 'none' : v.total < hull ? 'spare' : 'over';
    this.proposal.hidden = mode === 'none';
    this.proposal.classList.toggle('over', mode === 'over');
    for (const e of [this.spareLine, this.spareMove, this.applyBtn]) e.hidden = mode !== 'spare';
    for (const e of [this.overFigures, this.overWhy, this.fitBtn]) e.hidden = mode !== 'over';
    if (mode === 'none' || hull === null || !v.fit) return;
    const framework = (list: readonly api.Allocation[]): string => groupDigits(list.find((a) => a.key === 'framework')?.m3 ?? 0);
    if (mode === 'spare') {
      setText(this.spareLine, t.spare(groupDigits(hull - v.total)));
      setText(this.spareMove, t.spareMove(framework(v.allocations), framework(v.fit.allocations)));
    } else setText(this.overFigures, t.over(groupDigits(v.total), groupDigits(hull)));
  }

  private nameOf(id: number, group = true): string | null {
    const p = rowOf(this.host.design, id);
    return p ? rowLabel(p, this.host.companion, group ? undefined : { group: false }) : null;
  }

  private drawRows(): void {
    const v = this.now;
    if (!v) return;
    const t = TEXT.systems;
    const rows = volumeRows(v);
    this.shown = rows;
    // The pointer on a choice shows what it would make of the ship; else the change on show, against what was before it.
    const to = this.peek ? new Map(volumeRows(this.peek).map((r) => [r.key, r])) : null;
    const from = this.peek ? new Map(rows.map((r) => [r.key, r])) : this.was ? new Map(volumeRows(this.was).map((r) => [r.key, r])) : null;
    const max = v.hull.volume ?? 0;
    const off = max <= 0;
    const over = v.hull.volume !== null && v.total > v.hull.volume;
    const keys = rows.map((r) => r.key);
    const order: HTMLElement[] = [];
    for (const r of rows) {
      let e = this.rows.get(r.key);
      if (!e) this.rows.set(r.key, (e = this.makeRow(r.key)));
      const station = r.key.startsWith('bay:') || r.key.startsWith('ftl:') ? this.nameOf(Number(r.key.slice(4)), false) : null;
      const name = rowName(r.key, keys);
      setText(e.name, name);
      e.name.title = station ?? '';
      e.slider.setAttribute('aria-label', name);
      e.field.setAttribute('aria-label', name);
      // With several of a kind, a line says which station each is on, so "FTL drive 2" can be told apart.
      setText(e.where, station !== null && name !== t.rowName.bay && name !== t.rowName.ftl ? t.rowStation(station) : '');
      e.slider.max = String(max);
      e.slider.disabled = e.field.disabled = off;
      if (this.dragRow !== e.root) e.slider.value = String(r.m3);
      // A field the user is typing in is left alone.
      if (document.activeElement !== e.field) e.field.value = groupDigits(r.m3);
      const says = rowSays(to?.get(r.key) ?? r, from?.get(r.key), t.fromTo);
      setText(e.figure, says.text);
      e.figure.title = r.figure ?? '';
      e.root.classList.toggle('changed', says.changed);
      e.root.classList.toggle('over', over);
      order.push(e.root);
    }
    for (const k of [...this.rows.keys()]) if (!keys.includes(k as api.VolumeKey)) this.rows.delete(k);
    syncChildren(this.rowsEl, order);
    this.drawModules();
  }

  /** Every module of the ship, in the section under the sliders; a slider says when its own is missing. */
  private drawModules(): void {
    const t = TEXT.systems;
    const under: HTMLElement[] = [];
    const seen = new Set<string>();
    const keys = this.shown.map((r) => r.key);
    for (const place of inListOrder(this.places, keys)) {
      // Of several drives or bays each goes by its slider's name.
      const p = place.row !== null && place.slot === null && this.rows.has(place.row) ? { ...place, name: rowName(place.row, keys) } : place;
      const { id } = p;
      seen.add(id);
      let c = this.choices.get(id);
      if (!c) {
        c = new ModuleChoice(id, {
          toggle: () => {
            this.openPlace = this.openPlace === id ? null : id;
            this.clearPreview();
            this.drawModules();
          },
          fit: (place, which, m) => this.fitModule(place, which, m),
          preview: (edits) => this.preview(edits),
          nameOf: (part) => this.nameOf(part),
        });
        this.choices.set(id, c);
      }
      c.draw(p, this.openPlace === id, this.picked);
      under.push(c.element);
    }
    for (const k of [...this.choices.keys()]) if (!seen.has(k)) this.choices.delete(k);
    if (this.openPlace !== null && !seen.has(this.openPlace)) this.openPlace = null;
    for (const [key, e] of this.rows) {
      const lack = lackOf(key as api.VolumeKey, this.places);
      e.lack.hidden = lack === null;
      e.lack.disabled = lack === 'station';
      if (lack !== null) setText(e.lack, lack === 'station' ? t.lacksStation : lack === 'fit' ? t.wrongModule : t.lacksModule);
      e.lack.title = lack === 'station' ? '' : t.lacksModuleTip;
    }
    this.modulesHead.hidden = under.length === 0;
    syncChildren(this.modulesEl, under);
    this.drawMarks();
  }

  private drawMarks(): void {
    for (const [id, c] of this.choices) {
      const on = this.marked.has(id);
      c.element.classList.toggle('picked', on);
      if (on && this.goTo) {
        this.goTo = false;
        c.show();
      }
    }
  }

  private makeRow(key: api.VolumeKey): RowEls {
    const root = el('div', 'vrow');
    root.dataset.key = key;
    const name = el('span', 'name');
    const slider = el('input', 'slider');
    slider.type = 'range';
    slider.min = '0';
    slider.step = '1';
    const field = el('input', 'field');
    field.type = 'text';
    const figure = el('span', 'figure');
    const where = el('span', 'where');
    const lack = el('button', 'lack');
    lack.type = 'button';
    lack.hidden = true;
    lack.addEventListener('click', () => {
      const p = this.places.find((x) => x.row === key);
      if (!p) return;
      this.openPlace = p.id;
      this.clearPreview();
      this.drawModules();
      const c = this.choices.get(p.id);
      c?.focus();
      c?.show();
    });
    if (key === 'framework') root.title = TEXT.systems.frameworkTip;
    slider.title = [TEXT.systems.sliderTip(api.volumeName(key)), TEXT.systems.sliderFine].join('\n');
    root.append(name, slider, field, figure, lack, where);

    const rowNow = (): VolumeRow | undefined => this.shown.find((r) => r.key === key);
    const begin = (): void => {
      if (this.drag !== null) return;
      const row = rowNow();
      if (!row) return;
      this.begin();
      const host = this.host;
      this.dragRow = root;
      this.drag = new VolumeDrag(host, key, row.m3, TEXT.systems.label.volume(name.textContent ?? key), {
        // What moved is in the rows.
        changed: () => undefined,
        refused: (err) => reportRefusal(err, this.d.status),
        ended: (why) => {
          if (host !== this.host || this.disposed) return;
          if (why !== 'done' && this.held) this.blocked = true;
          this.drag = null;
          this.dragRow = null;
          this.end();
          // The slider goes to what the design holds (a framework dragged down springs back).
          const now = rowNow();
          if (now) slider.value = String(now.m3);
          this.drawChanges();
        },
      });
    };
    // With Shift held the slider goes a tenth of the pointer's way, from where it was when the key went down.
    let raw = 0;
    let fine: { raw: number; m3: number } | null = null;
    const wanted = (): number => {
      raw = Number(slider.value);
      if (!fine) return raw;
      const m3 = Math.round(Math.min(Number(slider.max), Math.max(0, fine.m3 + (raw - fine.raw) / FINE)));
      slider.value = String(m3);
      return m3;
    };
    slider.addEventListener('pointerdown', () => {
      this.held = true;
      this.blocked = false;
      raw = Number(slider.value);
      fine = null;
      begin();
    });
    slider.addEventListener('input', () => {
      if (this.drag === null) {
        // A drag that ended under the pointer (Esc, or the history moved on) stays ended until the pointer is pressed again.
        if (this.blocked) {
          slider.value = String(rowNow()?.m3 ?? slider.value);
          return;
        }
        begin();
      }
      const drag = this.drag;
      if (!drag || drag.key !== key) return;
      const m3 = wanted();
      field.value = groupDigits(m3);
      void drag.move(m3);
    });
    const release = (): void => {
      this.held = false;
      this.blocked = false;
      fine = null;
      void this.drag?.finish();
    };
    for (const e of ['change', 'pointerup', 'pointercancel']) slider.addEventListener(e, release);
    slider.addEventListener('pointermove', (e: PointerEvent) => {
      if (this.drag !== null) {
        if (!e.shiftKey) fine = null;
        else fine ??= { raw, m3: Number(slider.value) };
        return;
      }
      // Resting on it shows what the ship would be with the slider there, before a press.
      const box = slider.getBoundingClientRect();
      const frac = box.width > 0 ? Math.min(1, Math.max(0, (e.clientX - box.left) / box.width)) : 0;
      this.preview([api.setVolumes([{ key, m3: Math.round(frac * Number(slider.max)) }])]);
    });
    slider.addEventListener('pointerleave', () => this.clearPreview());
    field.addEventListener('change', () => {
      const row = rowNow();
      const r = readTyped(field.value, this.now?.hull.volume ?? 0);
      if (!r.ok || !row) {
        if (row) field.value = groupDigits(row.m3);
        // Text with dots or commas that can't be read as meant says so; a plain non-number just puts the old value back.
        if (!r.ok && r.why === 'separators') this.d.status(TEXT.systems.typedUnclear, 'problem');
        return;
      }
      field.value = groupDigits(r.value);
      if (r.value !== row.m3) void this.change(TEXT.systems.label.volume(name.textContent ?? key), () => [api.setVolumes([{ key, m3: r.value }])]);
    });
    field.addEventListener('keydown', (e: KeyboardEvent) => {
      if (e.key === 'Enter') field.blur();
    });
    return { root, name, slider, field, figure, where, lack };
  }
}
