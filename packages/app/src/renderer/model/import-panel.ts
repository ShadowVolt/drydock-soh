// SPDX-License-Identifier: MIT
// File › Import…'s panel in the tool slot: the picked file's name; Unit, Up axis, Part type, Winding and One part per
// piece; what the import makes (its size from the preview's box, core's report); and Apply and Cancel. The file's bytes
// go to the document worker once (DocumentHost.holdImport); the preview and the report name them by token. The file's
// origin lands on the 3D cursor, and a cursor move asks for both again there. Apply makes one undo step; a refusal
// (a file core can't read, say) shows in the panel and closes nothing.
import * as api from '@drydock-soh/core/api';
import type { ImportAnswer } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../worker-host';
import type { StatusFn } from '../status-message';
import { bareMessage, commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { partTypeNow, unwrittenType, wasWritten } from './new-part-choice';
import { ToolRun } from './tool-run';
import { importDefaults, importOptions, previewBox, sizeText, type ImportChoice, type ImportUnit } from './import-options';

/** The picked file, as main read it. */
export interface PickedModel {
  readonly name: string;
  readonly format: api.MeshFormat;
  readonly bytes: Uint8Array;
}

/** The report's memory line: what the import adds, and what is left of the game's limit after or how far past it goes. */
export function memoryLine(r: api.ImportReport): string {
  const added = TEXT.importer.bytes(r.bytesEstimate);
  return r.budgetLeftAfter < 0 ? TEXT.importer.memoryOver(added, TEXT.importer.bytes(-r.budgetLeftAfter)) : TEXT.importer.memory(added, TEXT.importer.bytes(r.budgetLeftAfter));
}

/** What the run needs of the document: the cursor, its steps, the worker's preview and report, and the held file. */
export type ImportHost = Pick<DocumentHost, 'cursor' | 'onCursor' | 'onChange' | 'preview' | 'importReport' | 'holdImport' | 'dropImport'>;

/**
 * The import without the DOM: the choices, the held file, the preview (ToolRun) and the report, each asked again on a
 * change of choice, a step on the design (which stales both) or a cursor move (which stales neither on its own, so it
 * is asked here). The report's answers come in order of asking: an older one is dropped.
 */
export class ImportRun {
  choice: ImportChoice;
  /** The last report answered for the choices and cursor now; null while the first is on its way. */
  report: Exclude<ImportAnswer, { stale: true }> | null = null;
  readonly run: ToolRun;
  readonly token: number;
  private asked = 0;
  private closed = false;
  private readonly offs: (() => void)[] = [];

  constructor(
    private readonly host: ImportHost,
    readonly file: PickedModel,
    io: { shown(): void; answered(): void; footer(): void },
    type: 'Hull' | 'Mesh' = 'Hull',
  ) {
    this.choice = importDefaults(file.format, type);
    this.token = host.holdImport(file.bytes);
    this.run = new ToolRun({
      edits: () => this.edits(),
      preview: (edits) => host.preview(edits),
      blocked: () => false,
      shown: () => io.shown(),
      answered: () => io.answered(),
      footer: () => io.footer(),
    });
    const again = (): void => this.ask(() => io.answered());
    this.offs.push(host.onCursor(again), host.onChange(again));
    again();
  }

  /** Core's options for the choices now, at the cursor now. */
  options(): api.ImportOptions {
    return importOptions(this.file.format, this.choice, this.host.cursor);
  }

  /** The one edit the import makes: core's importMesh on the held file. */
  edits(): api.Edit[] {
    return [{ op: 'importMesh', args: [{ held: this.token }, this.options()] } as unknown as api.Edit];
  }

  /** The undo step's name: core's own label for the part type. */
  label(): string {
    return TEXT.importer.step[this.choice.target];
  }

  /** A row changed: the preview and the report are asked again. */
  set(c: Partial<ImportChoice>, answered: () => void): void {
    this.choice = { ...this.choice, ...c };
    this.ask(answered);
  }

  private ask(answered: () => void): void {
    if (this.closed) return;
    this.run.schedule();
    const n = ++this.asked;
    void this.host.importReport(this.token, this.options()).then((a) => {
      if (this.closed || n !== this.asked || 'stale' in a) return;
      this.report = a;
      answered();
    });
  }

  /** The panel closed: no more answers are taken, and the worker lets go of the file. */
  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.run.close();
    for (const off of this.offs.splice(0)) off();
    this.host.dropImport(this.token);
  }
}

/**
 * The import's one undo step. The "as Mesh" tick the design doesn't hold yet is written in the same step, as a shape's
 * is (one undo takes both back). Never rejects: answers the refusal, or null when the step was made.
 */
export async function commitImport(host: DocumentHost, label: string, edits: readonly api.Edit[], status: StatusFn): Promise<{ refused: unknown } | null> {
  const remember = unwrittenType(host);
  const refused = await commitEditsOrReport(host, label, edits, status, undefined, remember === null ? undefined : api.setNewPartType(remember));
  if (refused === null) wasWritten(host);
  return refused;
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

function segButton(word: string, on: boolean, tip: string, click: () => void): HTMLButtonElement {
  const b = button(word, tip, 'choose', click);
  delete b.dataset.action;
  b.classList.toggle('on', on);
  b.setAttribute('aria-pressed', String(on));
  return b;
}

/** File › Import…'s panel (look brief §5.2-5.4 rows), in the tool slot under the hull tools' panel id. */
export class ImportPanel {
  readonly element: HTMLElement;
  private readonly import: ImportRun;
  /** The run calls back from its own constructor (its first ask): nothing is drawn until it is made. */
  private made = false;
  private disposed = false;
  private readonly offs: (() => void)[] = [];

  constructor(
    private readonly ctx: WorkspaceContext,
    file: PickedModel,
    private readonly done: () => void,
  ) {
    this.element = document.createElement('div');
    // The hull tools' panel id: one tool is in the slot at a time, and the look brief's rows are styled by it.
    this.element.id = 'tool-panel';
    this.element.dataset.panel = 'import';
    this.import = new ImportRun(ctx.session.host, file, {
      shown: () => {
        if (!this.made) return;
        const a = this.import.run.answer;
        this.ctx.view.toolPreview.show(a?.ok ? a : null);
        this.ctx.view.viewport.invalidate();
      },
      answered: () => this.render(),
      footer: () => this.render(),
    }, partTypeNow(ctx.session.host));
    this.made = true;
    this.offs.push(ctx.view.onUnits(() => this.render()));
    this.render();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.import.close();
    for (const off of this.offs.splice(0)) off();
    this.ctx.view.toolPreview.show(null);
    this.ctx.view.viewport.invalidate();
    this.element.remove();
  }

  private async apply(): Promise<void> {
    const r = this.import;
    const edits = await r.run.apply(() => false);
    if (!edits || this.disposed) return;
    const refused = await commitImport(this.ctx.session.host, r.label(), edits, this.ctx.status);
    if (this.disposed) return;
    if (refused !== null) {
      const err = refused.refused;
      r.run.refused({ refused: err instanceof Error ? bareMessage(err.message) : String(err) });
      return;
    }
    this.done();
  }

  private render(): void {
    if (this.disposed || !this.made) return;
    const el = this.element;
    const r = this.import;
    el.replaceChildren();
    const title = document.createElement('div');
    title.className = 'tool-title';
    title.textContent = r.file.name;
    el.append(title);
    const c = r.choice;
    const set = (p: Partial<ImportChoice>): void => r.set(p, () => this.render());
    const units = Object.keys(TEXT.importer.units) as ImportUnit[];
    const unit = document.createElement('select');
    unit.dataset.path = 'unit';
    for (const u of units) unit.append(new Option(TEXT.importer.units[u], u));
    unit.value = c.unit;
    unit.addEventListener('change', () => set({ unit: unit.value as ImportUnit }));
    el.append(
      this.row('unit', TEXT.importer.unit, TEXT.importer.unitTip, unit),
      this.row('upAxis', TEXT.importer.upAxis, TEXT.importer.upAxisTip, this.seg((['y', 'z'] as const).map((a) => [TEXT.importer.axes[a], c.upAxis === a, '', () => set({ upAxis: a })]))),
      this.row('target', TEXT.importer.type, TEXT.importer.typeTip, this.seg((['hull', 'mesh'] as const).map((t) => [TEXT.importer[t], c.target === t, '', () => set({ target: t })]))),
      this.row('orient', TEXT.importer.winding, TEXT.importer.windingTip, this.seg((['keep', 'outward', 'file'] as const).map((o) => [TEXT.importer.orient[o], c.orient === o, TEXT.importer.orientTips[o], () => set({ orient: o })]))),
    );
    const split = document.createElement('input');
    split.type = 'checkbox';
    split.dataset.path = 'split';
    split.checked = c.split;
    split.addEventListener('mousedown', (e) => e.preventDefault());
    split.addEventListener('change', () => set({ split: split.checked }));
    el.append(this.row('split', TEXT.importer.split, TEXT.importer.splitTip, split));
    el.append(this.makes());
    el.append(this.foot());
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
    for (const [word, on, tip, click] of options) seg.append(segButton(word, on, tip, () => !on && click()));
    return seg;
  }

  /** What the import makes: the preview's size and core's report, or the refusal in core's words. */
  private makes(): HTMLElement {
    const box = document.createElement('div');
    box.className = 'import-makes';
    const head = document.createElement('div');
    head.className = 'tool-sub';
    head.textContent = TEXT.importer.makes;
    box.append(head);
    const line = (role: string, text: string, kind?: 'problem' | 'warning'): void => {
      const p = document.createElement('p');
      p.className = kind ? `msg ${kind}` : 'msg';
      p.dataset.role = role;
      p.textContent = text;
      box.append(p);
    };
    const a = this.import.run.answer;
    if (a && !a.ok) line('refusal', bareMessage(a.refused), 'problem');
    const rep = this.import.report;
    if (rep && !rep.ok) {
      if (!(a && !a.ok && bareMessage(a.refused) === bareMessage(rep.refused))) line('refusal', bareMessage(rep.refused), 'problem');
      return box;
    }
    const b = a?.ok ? previewBox(a.parts) : null;
    if (b) line('size', sizeText(b, this.ctx.units()));
    if (!rep) {
      line('reading', TEXT.importer.reading);
      return box;
    }
    const r = rep.report;
    line('report', TEXT.importer.report(r.triangles, r.parts, r.flippedToCw));
    if (r.faces < r.triangles) line('faces', TEXT.importer.faces(r.faces));
    if (r.bent > 0) line('bent', TEXT.importer.bent(r.bent));
    if (this.import.file.format !== 'obj') line('triangles-only', TEXT.importer.trianglesOnly);
    line('memory', memoryLine(r));
    if (r.warning) line('warning', bareMessage(r.warning), 'warning');
    return box;
  }

  private foot(): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'tool-foot-wrap';
    const foot = document.createElement('div');
    foot.className = 'tool-foot';
    const state = document.createElement('span');
    state.className = 'state';
    state.dataset.role = 'state';
    const run = this.import.run;
    if (run.foot === 'updating') state.textContent = TEXT.toolPanel.updating;
    else if (run.foot === 'failed') state.textContent = TEXT.toolPanel.previewFailed;
    const cancel = button(TEXT.toolPanel.cancel, TEXT.toolPanel.cancelTip, 'cancel', () => this.done());
    const can = run.canApply;
    const apply = button(TEXT.toolPanel.apply, can ? TEXT.toolPanel.applyTip : TEXT.toolPanel.applyWait, 'apply', () => void this.apply());
    apply.className = 'primary';
    apply.disabled = !can;
    foot.append(state, cancel, apply);
    wrap.append(foot);
    return wrap;
  }
}
