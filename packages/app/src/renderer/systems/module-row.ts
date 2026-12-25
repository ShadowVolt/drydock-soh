// SPDX-License-Identifier: MIT
// The module row (Systems S2 Task 3): the module of the selected station, console or turret, and the modules that fit it. It
// shows in the Systems tab and in the item panel while such parts are selected. Pointing at a module, or going to it with the
// keys, shows the report lines and the checks that would change (the worker's preview answer, no undo step); a click fits it on
// every selected part in one undo step, as at a slider (module-choice.ts). Several selected parts of one system change
// together; parts of different systems say so and offer nothing. What fits, and which shield or sensor station the ship
// uses, comes from core (api.partModule); the page works out nothing of its own. One transporter station has the number of its
// pads here too: core finds the places for more of them.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { SystemsAnswer, SystemsView } from '../../shared/doc-protocol';
import type { DocumentHost } from '../document';
import { reportRefusal } from '../workspaces';
import type { StatusFn } from '../status-message';
import { rowLabel } from '../view/picking';
import { rowOf } from '../view/part-rows';
import { el, syncChildren } from './dom';
import { moduleIcon, setModuleIcon } from './module-icons';
import { changedLines } from './volume-rows';
import { orNull } from '../core-log';

/** How long the pointer rests on an option before the preview is asked for; every move restarts the rest. */
export const ROW_PREVIEW_DELAY_MS = 100;

/** What the row needs of a tab's document host. */
export type RowHost = Pick<DocumentHost, 'design' | 'companion' | 'mark' | 'edit' | 'systems' | 'onChange'>;

/** What the row needs of its window. */
export interface RowContext {
  readonly host: () => RowHost;
  readonly status: StatusFn;
}

/** The selected parts as the row reads them: nothing to show, one sentence, or a swap on these parts. */
export type RowState =
  | { kind: 'none' }
  | { kind: 'say'; text: string }
  | { kind: 'swap'; ids: readonly number[]; modules: readonly api.PartModule[] };

/** The row's state for `ids` in design `d`: parts that hold no module the user picks are left out, and a turret an old version saved says so. */
export function rowState(d: api.Design, ids: readonly number[]): RowState {
  const t = TEXT.systems.partModule;
  const modules: api.PartModule[] = [];
  let oldTurret = false;
  for (const id of ids) {
    const m = api.partModule(d, id);
    if (m) modules.push(m);
    else if (rowOf(d, id)?.type === api.PART_TYPES.Turret) oldTurret = true;
  }
  if (!modules.length) return oldTurret && ids.length === 1 ? { kind: 'say', text: t.oldTurret } : { kind: 'none' };
  if (modules.some((m) => m.system !== modules[0]!.system)) return { kind: 'say', text: t.mixed };
  return { kind: 'swap', ids: modules.map((m) => m.part), modules };
}

export class ModuleRow {
  readonly element: HTMLElement;
  private readonly name = el('p', 'part-name');
  private readonly current = el('p', 'part-module');
  private readonly line = el('p', 'part-line');
  private readonly padsRow = el('label', 'pads-row');
  private readonly pads = el('input', 'pads');
  private readonly padsHelp = el('p', 'part-line pads-help', TEXT.systems.partModule.padsHelp);
  private readonly options = el('div', 'options');
  private readonly previewEl = el('div', 'row-preview');
  private readonly noteEl = el('p', 'part-note');
  private readonly optionEls = new Map<number, HTMLButtonElement>();

  private ids: readonly number[] = [];
  private state: RowState = { kind: 'none' };
  private host: RowHost;
  private offHost: () => void;
  private disposed = false;
  private token = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** The view of the design as shown, with the mark it was asked at: what previews compare against. */
  private base: { mark: string; quality: number; view: SystemsView } | null = null;
  private hovered: number | null = null;

  constructor(private readonly ctx: RowContext) {
    this.element = el('section', 'module-row');
    this.element.hidden = true;
    this.previewEl.hidden = true;
    this.noteEl.hidden = true;
    this.pads.type = 'number';
    this.pads.min = '0';
    this.pads.max = '255';
    this.pads.title = TEXT.systems.partModule.padsTip;
    this.padsRow.append(el('span', '', TEXT.systems.partModule.pads), this.pads);
    this.pads.addEventListener('change', () => void this.setPads());
    this.pads.addEventListener('keydown', (e: KeyboardEvent) => {
      if (e.key === 'Enter') this.pads.blur();
    });
    this.element.append(el('h4', '', TEXT.systems.partModule.head), this.name, this.padsRow, this.padsHelp, this.current, this.line, this.options, this.previewEl, this.noteEl);
    this.host = ctx.host();
    this.offHost = this.host.onChange(() => this.reread());
  }

  dispose(): void {
    this.disposed = true;
    this.offHost();
    this.stopPreview();
    this.element.remove();
  }

  /** Shows the row for the selected parts `ids`. */
  show(ids: readonly number[]): void {
    if (this.disposed) return;
    const host = this.ctx.host();
    if (host !== this.host) {
      this.offHost();
      this.host = host;
      this.offHost = host.onChange(() => this.reread());
      this.base = null;
    }
    const same = ids.length === this.ids.length && ids.every((id, i) => id === this.ids[i]);
    this.ids = [...ids];
    if (!same) {
      this.hovered = null;
      this.noteEl.hidden = true;
      this.stopPreview();
    }
    this.draw();
  }

  /** The design changed (an edit, an undo, Claude's call): the row reads it again, so its marks and list are the design's. */
  private reread(): void {
    if (this.disposed) return;
    this.base = null;
    this.draw();
    // A preview showing was worked out for the old design.
    if (this.previewEl.hidden) return;
    this.stopPreview();
    if (this.hovered !== null) this.askPreview(this.hovered);
  }

  // ------------------------------------------------------------------ drawing

  private draw(): void {
    const t = TEXT.systems.partModule;
    const host = this.host;
    this.state = rowState(host.design, this.ids);
    const s = this.state;
    this.element.hidden = s.kind === 'none';
    this.element.dataset.state = s.kind;
    if (s.kind === 'none') {
      this.stopPreview();
      return;
    }
    this.drawPads(s);
    if (s.kind === 'say') {
      this.name.textContent = '';
      this.current.textContent = '';
      this.line.textContent = s.text;
      this.options.replaceChildren();
      this.optionEls.clear();
      return;
    }
    const first = s.modules[0]!;
    this.name.textContent = s.ids.length === 1 ? this.partName(s.ids[0]!) : t.many(s.ids.length);
    const cids = new Set(s.modules.map((m) => m.module));
    const now = cids.size === 1 ? [...cids][0]! : null;
    this.current.textContent = `${t.current}: ${now === null ? '' : now === 0 ? t.none : (api.moduleInfo(now)?.name ?? String(now))}`;
    // The ship counts one shield and one sensor module: a swap on any other station changes nothing yet, and the row names the one that counts.
    const unused = s.modules.filter((m) => !m.counts);
    this.line.textContent = unused.length ? [t.notCounted(this.partName(unused[0]!.first)), t.notCountedGame].join(' ') : now === 0 ? t.noneFitted : '';
    const wanted: HTMLElement[] = [];
    for (const m of first.fits) {
      let b = this.optionEls.get(m.cid);
      if (!b) {
        b = el('button', 'option');
        b.type = 'button';
        b.dataset.cid = String(m.cid);
        b.title = t.optionTip;
        const pic = moduleIcon();
        setModuleIcon(pic, m.cid);
        b.append(pic, el('span', 'module-name', m.name));
        b.addEventListener('click', () => void this.fit(m.cid));
        b.addEventListener('pointerenter', () => this.hover(m.cid));
        b.addEventListener('pointerleave', () => this.leave());
        // Arrowing to an option with the keys shows the same as the pointer on it.
        b.addEventListener('focus', () => this.hover(m.cid));
        b.addEventListener('blur', () => this.leave());
        this.optionEls.set(m.cid, b);
      }
      b.classList.toggle('current', m.cid === now);
      b.setAttribute('aria-pressed', String(m.cid === now));
      wanted.push(b);
    }
    for (const k of [...this.optionEls.keys()]) if (!first.fits.some((m) => m.cid === k)) this.optionEls.delete(k);
    syncChildren(this.options, wanted);
  }

  /** The station whose pads the field sets: one picked transporter station or console. */
  private padStation: number | null = null;
  private drawPads(s: RowState): void {
    const one = s.kind === 'swap' && s.ids.length === 1 ? rowOf(this.host.design, s.ids[0]!) : null;
    const part = one && (one.type === api.PART_TYPES.StationTransporter || one.type === api.PART_TYPES.ConsoleTransporter) ? api.getPart(this.host.design, one.id) : null;
    // A number typed for one station is never left in the field of another.
    const same = part !== null && part.id === this.padStation;
    this.padStation = part?.id ?? null;
    this.padsRow.hidden = this.padsHelp.hidden = part === null;
    if (part && !(same && document.activeElement === this.pads)) this.pads.value = String(api.readPads(part).length);
  }

  private async setPads(): Promise<void> {
    const id = this.padStation, host = this.host;
    const part = id === null ? null : api.getPart(host.design, id);
    if (id === null || !part) return;
    const had = api.readPads(part).length, n = Number(this.pads.value);
    if (this.pads.value.trim() === '' || !Number.isInteger(n) || n < 0 || n > 255) {
      this.pads.value = String(had);
      return;
    }
    if (n === had) return;
    try {
      const change = await host.edit(TEXT.systems.partModule.padsLabel(n), api.handEdits([api.setStationPads(id, n)], host.companion));
      this.noteEl.textContent = change?.notes?.join(' ') ?? '';
      this.noteEl.hidden = !this.noteEl.textContent;
    } catch (err) {
      reportRefusal(err, this.ctx.status);
      if (this.padStation === id) this.pads.value = String(had);
    }
    if (!this.disposed) this.draw();
  }

  private partName(id: number): string {
    const p = rowOf(this.host.design, id);
    return p ? rowLabel(p, this.host.companion) : TEXT.systems.partModule.gone;
  }

  // ------------------------------------------------------------------ fitting

  private async fit(cid: number): Promise<void> {
    const s = this.state;
    if (s.kind !== 'swap' || s.modules.every((m) => m.module === cid)) return;
    const host = this.host;
    const name = api.moduleInfo(cid)?.name ?? String(cid);
    // Parts already holding it are left out, so the step changes what changes and its undo brings that back.
    const ids = s.modules.filter((m) => m.module !== cid).map((m) => m.part);
    this.hovered = null;
    this.stopPreview();
    try {
      const change = await host.edit(TEXT.systems.partModule.label(name, ids.length), api.handEdits(ids.map((id) => api.setPartModule(id, cid)), host.companion));
      this.noteEl.textContent = change?.notes?.join(' ') ?? '';
      this.noteEl.hidden = !this.noteEl.textContent;
    } catch (err) {
      reportRefusal(err, this.ctx.status);
    }
    if (!this.disposed) this.draw();
  }

  // ------------------------------------------------------------------ the preview at the pointer

  private hover(cid: number): void {
    if (this.state.kind !== 'swap' || this.state.modules.every((m) => m.module === cid)) return;
    this.hovered = cid;
    this.stopPreview();
    // Asked once the pointer rests: the worker can't set a report in progress aside.
    this.timer = setTimeout(() => {
      this.timer = null;
      this.askPreview(cid);
    }, ROW_PREVIEW_DELAY_MS);
  }

  private leave(): void {
    this.hovered = null;
    this.stopPreview();
  }

  private stopPreview(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.token++;
    this.previewEl.hidden = true;
    this.previewEl.replaceChildren();
  }

  /** The quality the numbers are worked out at: the design's chosen one. */
  private quality(): number {
    return api.qualityOf(this.host.companion);
  }

  private askPreview(cid: number): void {
    const s = this.state;
    if (s.kind !== 'swap') return;
    const asked = ++this.token;
    const host = this.host;
    const q = this.quality();
    const edits = s.modules.filter((m) => m.module !== cid).map((m) => api.setPartModule(m.part, cid));
    if (!edits.length) return;
    const go = async (): Promise<void> => {
      const mark = host.mark;
      let base = this.base;
      if (!base || base.mark !== mark || base.quality !== q) {
        const a = await host.systems(q).catch(orNull("a module's figures"));
        if (!a?.ok) return;
        base = { mark, quality: q, view: a.view };
        if (asked === this.token) this.base = base;
      }
      const b: SystemsAnswer | null = await host.systems(q, edits).catch(orNull("a module's figures"));
      // An answer is shown only while it is the newest ask, for this design, and the pointer or the keys are still on that module.
      if (!b?.ok || asked !== this.token || this.disposed || host !== this.host || host.mark !== mark) return;
      if (this.hovered !== cid) return;
      this.showPreview(b.view, base.view);
    };
    void go();
  }

  private showPreview(now: SystemsView, was: SystemsView): void {
    const t = TEXT.systems;
    const lines = changedLines(now.report, was.report, {
      changed: (n, w) => t.previewChanged(n, w),
      added: (n) => t.previewAdded(n),
      gone: (w) => t.previewGone(w),
    });
    const problems = [...(now.problems?.starts ?? []).map((x) => t.previewStarts(x)), ...(now.problems?.clears ?? []).map((x) => t.previewClears(x))];
    const all = [...lines, ...problems];
    this.previewEl.replaceChildren(el('h4', '', t.previewHead), ...(all.length ? all.map((l) => el('div', 'line', l)) : [el('p', 'message', t.previewNone)]));
    this.previewEl.hidden = false;
  }
}
