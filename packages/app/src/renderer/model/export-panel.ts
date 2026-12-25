// SPDX-License-Identifier: MIT
// File › Export…'s panel in the tool slot: Parts (Selected or Whole design), Format (OBJ or GLB), Unit and Up axis,
// what the file will hold, and Export, which writes the file through core's exportMesh and main's save dialog. What the
// user sees is what goes in: hidden parts and parts outside local view are left out of both choices, and Whole design
// takes the shown Hull and Mesh parts. Exporting changes nothing in the design and adds no undo step.
// Prior art: Blender's File › Export › Wavefront (.obj) and glTF 2.0 (.glb), with their Limit to Selected Objects,
// scale and up-axis options.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { bareMessage, type WorkspaceContext } from '../workspaces';
import { IMPORT_UNITS, type ImportUnit } from './import-options';
import { partRows } from '../view/part-rows';

/** What the export panel's rows choose. */
export interface ExportChoice {
  readonly parts: 'selected' | 'whole';
  readonly format: 'obj' | 'glb';
  readonly unit: ImportUnit;
  readonly upAxis: 'y' | 'z';
}

/** The choices the panel opens with: the selection when there is one, else the whole design; GLB, meters, Y up. */
export function exportDefaults(selected: number): ExportChoice {
  return { parts: selected > 0 ? 'selected' : 'whole', format: 'glb', unit: 'm', upAxis: 'y' };
}

/** Core's options for the choices. */
export function exportOptions(c: ExportChoice): api.ExportOptions {
  return { format: c.format, unitsToFeet: IMPORT_UNITS[c.unit], upAxis: c.upAxis };
}

/**
 * The parts the file takes for `c`: the selected ones (`selected`) not in `skip`, or the shown Hull and Mesh parts of
 * `d` (those not in `skip`); or why there are none, in the panel's words.
 */
export function exportIds(d: api.Design, c: ExportChoice, selected: readonly number[], skip: ReadonlySet<number>): { ids: number[] } | { refused: string } {
  if (c.parts === 'selected') {
    const ids = [...new Set(selected)].filter((id) => !skip.has(id));
    return ids.length ? { ids } : { refused: TEXT.exporter.nothingSelected };
  }
  const kinds = new Set<number>([api.PART_TYPES.Hull, api.PART_TYPES.Mesh]);
  const ids = [...new Set(partRows(d).filter((p) => kinds.has(p.type) && !skip.has(p.id)).map((p) => p.id))];
  return ids.length ? { ids } : { refused: TEXT.exporter.nothingShown };
}

/** The file name the save dialog starts at: the design's name with the format's ending. */
export function exportFileName(design: string, format: 'obj' | 'glb'): string {
  return `${design.replace(/\.soh$/i, '') || TEXT.document.untitled}.${format}`;
}

function button(text: string, tip: string, action: string, click: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.title = tip;
  b.dataset.action = action;
  b.textContent = text;
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', click);
  return b;
}

/** What the panel says of the faces of an OBJ export; `f` as core's exportFaces counts them. */
export function facesLines(f: api.ExportedFaces): string[] {
  const e = TEXT.exporter;
  return [
    ...(f.holes > 0 ? [e.holes(f.holes)] : []),
    ...(f.cut > f.holes ? [e.uneven(f.cut - f.holes)] : []),
    ...(f.trianglesOnly > 0 ? [e.tooLarge(f.trianglesOnly)] : []),
  ];
}

/** File › Export…'s panel (look brief §5.2-5.4 rows), in the tool slot under the hull tools' panel id. */
export class ExportPanel {
  readonly element: HTMLElement;
  choice: ExportChoice;
  /** A refusal from core or a write that failed, shown until the next choice. */
  private failed: string | null = null;
  private running = false;
  /** The last faces count and what it was of: finding a large design's faces is too slow to do at each redraw. */
  private counted: { design: unknown; ids: string; lines: readonly string[] } | null = null;
  private disposed = false;
  private readonly offs: (() => void)[] = [];

  constructor(
    private readonly ctx: WorkspaceContext,
    private readonly done: () => void,
  ) {
    this.element = document.createElement('div');
    // The hull tools' panel id: one tool is in the slot at a time, and the look brief's rows are styled by it.
    this.element.id = 'tool-panel';
    this.element.dataset.panel = 'export';
    this.choice = exportDefaults(this.selected().length);
    const again = (): void => this.render();
    this.offs.push(ctx.selection.onChange(again), ctx.session.host.onChange(again), ctx.view.shown.onLocal(again));
    this.render();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const off of this.offs.splice(0)) off();
    this.element.remove();
  }

  private selected(): readonly number[] {
    const skip = this.ctx.view.shown.putAway();
    return this.ctx.selection.whole.filter((id) => !skip.has(id));
  }

  private plan(): { ids: number[] } | { refused: string } {
    return exportIds(this.ctx.session.host.design, this.choice, this.selected(), this.ctx.view.shown.putAway());
  }

  private set(c: Partial<ExportChoice>): void {
    this.choice = { ...this.choice, ...c };
    this.failed = null;
    this.render();
  }

  /** Writes the file: core's bytes, then main's save dialog. A cancel changes nothing and leaves the panel open. */
  private async export(): Promise<void> {
    const plan = this.plan();
    if (!('ids' in plan) || this.running) return;
    let bytes: Uint8Array;
    try {
      bytes = api.exportMesh(this.ctx.session.host.design, plan.ids, exportOptions(this.choice));
    } catch (e) {
      this.failed = bareMessage(e instanceof Error ? e.message : String(e));
      return this.render();
    }
    this.running = true;
    this.render();
    const r = await window.drydock.saveExport(exportFileName(this.ctx.session.name, this.choice.format), bytes);
    this.running = false;
    if (this.disposed) return;
    if (r.ok) {
      this.ctx.status(TEXT.exporter.saved(r.name), 'note');
      return this.done();
    }
    if (r.reason !== 'cancelled') {
      this.failed = r.reason;
      this.ctx.status(r.reason, 'problem');
    }
    this.render();
  }

  private render(): void {
    if (this.disposed) return;
    const el = this.element;
    const c = this.choice;
    el.replaceChildren();
    const title = document.createElement('div');
    title.className = 'tool-title';
    title.textContent = TEXT.exporter.title;
    el.append(title);
    const unit = document.createElement('select');
    unit.dataset.path = 'unit';
    for (const u of Object.keys(TEXT.importer.units) as ImportUnit[]) unit.append(new Option(TEXT.importer.units[u], u));
    unit.value = c.unit;
    unit.addEventListener('change', () => this.set({ unit: unit.value as ImportUnit }));
    const e = TEXT.exporter;
    el.append(
      this.row('parts', e.parts, e.partsTip, this.seg([[e.selected, c.parts === 'selected', e.selectedTip, () => this.set({ parts: 'selected' })], [e.whole, c.parts === 'whole', e.wholeTip, () => this.set({ parts: 'whole' })]])),
      this.row('format', e.format, e.formatTip, this.seg((['obj', 'glb'] as const).map((f) => [e.formats[f], c.format === f, '', () => this.set({ format: f })]))),
      this.row('unit', e.unit, e.unitTip, unit),
      this.row('upAxis', e.upAxis, e.upAxisTip, this.seg((['y', 'z'] as const).map((a) => [TEXT.importer.axes[a], c.upAxis === a, '', () => this.set({ upAxis: a })]))),
    );
    const plan = this.plan();
    const line = (role: string, text: string, kind?: 'problem'): void => {
      const p = document.createElement('p');
      p.className = kind ? `msg ${kind}` : 'msg';
      p.dataset.role = role;
      p.textContent = text;
      el.append(p);
    };
    if ('ids' in plan) line('holds', e.holds(plan.ids.length));
    else line('refusal', plan.refused, 'problem');
    if (c.format === 'glb') line('faces', TEXT.exporter.glbTriangles);
    else if ('ids' in plan) for (const text of this.faceLines(plan.ids)) line('faces', text);
    if (this.failed !== null) line('failed', this.failed, 'problem');
    const wrap = document.createElement('div');
    wrap.className = 'tool-foot-wrap';
    const foot = document.createElement('div');
    foot.className = 'tool-foot';
    const state = document.createElement('span');
    state.className = 'state';
    const cancel = button(TEXT.toolPanel.cancel, TEXT.toolPanel.cancelTip, 'cancel', () => this.done());
    const go = button(e.export, e.exportTip, 'export', () => void this.export());
    go.className = 'primary';
    go.disabled = !('ids' in plan) || this.running;
    foot.append(state, cancel, go);
    wrap.append(foot);
    el.append(wrap);
  }

  private faceLines(ids: readonly number[]): readonly string[] {
    const design = this.ctx.session.host.design;
    const key = ids.join();
    if (this.counted?.design !== design || this.counted.ids !== key) {
      let lines: string[] = [];
      // A refusal is the export's own to give, with its reason, once it is asked for.
      try {
        lines = facesLines(api.exportFaces(design, ids));
      } catch {
        lines = [];
      }
      this.counted = { design, ids: key, lines };
    }
    return this.counted.lines;
  }

  private row(key: string, label: string, tip: string, control: HTMLElement): HTMLElement {
    const box = document.createElement('div');
    box.className = 'prop';
    box.dataset.path = key;
    const name = document.createElement('label');
    name.className = 'name';
    name.textContent = label;
    name.title = tip;
    box.append(name, control);
    return box;
  }

  private seg(options: readonly (readonly [string, boolean, string, () => void])[]): HTMLElement {
    const seg = document.createElement('div');
    seg.className = 'seg';
    for (const [word, on, tip, click] of options) {
      const b = button(word, tip, 'choose', () => !on && click());
      delete b.dataset.action;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      seg.append(b);
    }
    return seg;
  }
}
