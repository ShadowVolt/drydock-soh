// SPDX-License-Identifier: MIT
// What the Item panel says of a picked part besides its place: its Size, typed; the cuts a body keeps, each to be opened or taken out; and, for a body that another
// program changed since, the two ways on. And the word of warning on a tool that can't keep a body's lines.
import './body.css';
import * as api from '@drydock-soh/core/api';
import type { HullToolOp } from '../../../shared/hull-tool-list';
import { TEXT } from '../../../shared/text';
import { icon } from '../../icons';
import { button, lengthText, TypedField } from '../../interior/fields';
import { el } from '../../systems/dom';
import { parseLength } from '../../units';
import { bodyOf, formsOf, shapedByHand } from '../../view/drawn-forms';
import { ownBox, rowOf } from '../../view/part-rows';
import { aboutPivot } from '../../view/transform';
import { commitEditsOrReport, type WorkspaceContext } from '../../workspaces';

const T = TEXT.model.body.parts;
/** A part thinner than this has no size that way: a tenth of a millimeter. */
const FLAT_FT = 0.0003;

/** Width, length and height of one part in object mode, typed. It is scaled from its middle. */
export class SizeRow {
  readonly element = el('div', 'item-group size-row');
  private readonly fields: readonly TypedField<number>[];

  constructor(protected readonly ctx: WorkspaceContext) {
    this.fields = T.sizes.map((name, axis) => {
      const f = new TypedField<number>({ unit: () => ctx.units(), take: (text, part) => this.enter(text, part, axis as 0 | 1 | 2) });
      f.input.dataset.field = `size-${'xyz'[axis]}`;
      f.input.setAttribute('aria-label', `${T.size}, ${name}`);
      const line = el('div', 'prop');
      line.title = T.sizeTip;
      line.append(el('span', 'name', name), f.element);
      this.element.append(line);
      return f;
    });
    this.element.hidden = true;
  }

  /** Shows the row for the selected parts `ids`: for one that has faces of its own. */
  show(ids: readonly number[]): void {
    const { design } = this.ctx.session.host;
    const id = ids.length === 1 ? ids[0]! : null;
    const box = id !== null && rowOf(design, id)?.faces ? ownBox(design, id) : null;
    this.element.hidden = box === null;
    if (!box || id === null) return;
    const units = this.ctx.units();
    for (const [k, f] of this.fields.entries()) {
      const size = box.max[k]! - box.min[k]!;
      f.show(lengthText(size, units), id, size < FLAT_FT ? T.noSize : null);
    }
  }

  /** Null when it was taken, else why not. */
  private enter(text: string, part: number, axis: 0 | 1 | 2): string | null {
    const ft = parseLength(text, this.ctx.units());
    if (ft === null) return TEXT.units.notALength(text);
    if (ft < FLAT_FT) return T.sizeRange;
    const { host } = this.ctx.session;
    const box = ownBox(host.design, part);
    const size = box ? box.max[axis]! - box.min[axis]! : 0;
    // Gone, or flattened, since the number was typed.
    if (!box || size < FLAT_FT) return null;
    const by: [number, number, number] = [1, 1, 1];
    by[axis] = ft / size;
    const middle = [0, 1, 2].map((k) => (box.min[k]! + box.max[k]!) / 2) as unknown as api.Vec3;
    void commitEditsOrReport(host, T.sizeStep, [api.transformParts([part], aboutPivot(middle, api.scaling(by)))], this.ctx.status, this.ctx.view.shown.watchLeft([part])).then(() => this.show([part]));
    return null;
  }

  dispose(): void {
    this.element.remove();
  }
}

/** What the core said last about the cuts of a part. */
interface Asked {
  readonly d: api.Design;
  readonly c: api.Companion;
  readonly id: number;
  readonly rows: readonly api.CutRow[];
}

/** The names of a body's cuts, by what each did; those of one name are numbered. */
export function cutNames(rows: readonly api.CutRow[]): string[] {
  const own = rows.map((r) => {
    const kind = r.op === 'addPlates' ? 'plates' : (r.mode ?? (r.op === 'slicePart' ? 'trim' : 'pocket'));
    return Object.hasOwn(T.cut, kind) ? T.cut[kind as keyof typeof T.cut] : T.cut.pocket;
  });
  const seen = new Map<string, number>();
  return own.map((name) => {
    if (own.filter((n) => n === name).length === 1) return name;
    const n = (seen.get(name) ?? 0) + 1;
    seen.set(name, n);
    return T.numbered(name, n);
  });
}

/** The cuts of a selected body, and what to do when it was changed elsewhere (Keep It as It Is, Go Back to the Drawing). */
export class BodyParts {
  readonly element = el('section', 'module-row body-parts');
  private readonly changed = el('div', 'body-changed');
  private readonly cuts = el('div', 'body-cuts');
  private readonly convertRow = el('div', 'body-buttons body-convert');
  private readonly off: () => void;
  private ids: readonly number[] = [];
  private asked: Asked | null = null;
  /** What the list shows, as text, so that one that shows the same isn't made anew under the pointer. */
  private listed = '';

  constructor(protected readonly ctx: WorkspaceContext, private readonly onConvertToLoft?: (part: number) => void) {
    const buttons = el('div', 'body-buttons');
    const way = (word: string, tip: string, edit: (part: number) => api.Edit): HTMLButtonElement => {
      const b = button(word, () => {
        const { part } = this;
        if (part !== null) this.step(word, () => edit(part));
      });
      b.title = tip;
      return b;
    };
    buttons.append(way(T.keep, T.keepTip, (part) => api.setBody(part, { fromFaces: true })), way(T.goBack, T.goBackTip, (part) => api.redraw(part)));
    this.changed.append(el('p', 'part-note', T.changed), buttons);
    const convertBtn = button(TEXT.primitive.convertToLoft, () => void this.convert());
    convertBtn.title = TEXT.primitive.convertToLoftTip;
    convertBtn.dataset.convertToLoft = '';
    this.convertRow.append(convertBtn);
    this.convertRow.hidden = true;
    this.element.append(this.changed, this.cuts, this.convertRow);
    this.element.hidden = true;
    // Another cut is open, or the part itself again.
    this.off = ctx.view.edit.body.onChange((what) => void (what === 'subject' && this.show(this.ids)));
  }

  private async convert(): Promise<void> {
    const id = this.part;
    if (id === null) return;
    const { host } = this.ctx.session;
    const errText = await commitEditsOrReport(host, TEXT.primitive.convertToLoft, [api.convertToForm(id)], this.ctx.status);
    if (errText === null) this.onConvertToLoft?.(id);
  }

  /** The part it is about: the one open in edit mode, else the one selected. */
  private get part(): number | null {
    const { edit } = this.ctx.view;
    return edit.on ? edit.part : this.ids.length === 1 ? this.ids[0]! : null;
  }

  /** Shows them for the selected parts `ids`, in object mode and for the part that is open in edit mode. */
  show(ids: readonly number[]): void {
    this.ids = ids;
    const { design: d, companion: c } = this.ctx.session.host;
    const id = this.part;
    const partRow = id !== null ? rowOf(d, id) : null;
    const exists = partRow !== null && partRow !== undefined;
    const body = exists ? bodyOf(c, id!) : null;
    const isBody = body !== null;
    const isForm = exists && formsOf(c).has(id!);
    const isPrimitive = body?.primitive != null;
    const elsewhere = isBody && this.changedSince(d, c, id!);
    const rows = (isBody || isForm) && !elsewhere ? this.rowsOf(d, c, id!) : [];
    const showConvert = !this.ctx.view.edit.on && exists && !isForm && !isPrimitive && !elsewhere && (partRow.typeName === 'Hull' || partRow.typeName === 'Mesh');
    this.changed.hidden = !elsewhere;
    this.cuts.hidden = rows.length === 0;
    this.convertRow.hidden = !showConvert;
    this.element.hidden = !elsewhere && rows.length === 0 && !showConvert;
    if (id !== null && rows.length) this.list(id, rows);
    else {
      this.cuts.replaceChildren();
      this.listed = '';
    }
  }

  private changedSince(d: api.Design, c: api.Companion, id: number): boolean {
    try {
      return shapedByHand(d, c, id);
    } catch (err) {
      console.warn('whether a body was changed elsewhere could not be told', err);
      return false;
    }
  }
  private rowsOf(d: api.Design, c: api.Companion, id: number): readonly api.CutRow[] {
    const was = this.asked;
    if (was && was.d === d && was.c === c && was.id === id) return was.rows;
    let rows: readonly api.CutRow[] = [];
    try {
      rows = api.cutsOf(d, c, id);
    } catch (err) {
      console.warn('the cuts of a body could not be read', err);
    }
    this.asked = { d, c, id, rows };
    return rows;
  }

  private list(id: number, rows: readonly api.CutRow[]): void {
    const subject = this.ctx.view.edit.body.subject;
    const open = subject?.part === id ? subject.cut : null;
    const key = JSON.stringify([id, open, rows]);
    if (key === this.listed) return;
    this.listed = key;
    const names = cutNames(rows);
    const head = el('div', 'body-cuts-head');
    const clear = button(T.clearCuts, () => this.steps(T.clearCutsStep, () => [...rows].reverse().map((r) => api.setCutter(id, r.step, null))));
    clear.title = T.clearCutsTip;
    clear.dataset.clearCuts = '';
    head.append(el('h4', '', T.cuts), clear);
    const out: HTMLElement[] = [head];
    if (open !== null) {
      const back = button(T.back, () => this.open(id, null));
      back.title = T.backTip;
      back.dataset.back = '';
      out.push(back);
    }
    for (const [i, r] of rows.entries()) {
      const row = el('div', 'body-cut');
      row.dataset.step = String(r.step);
      row.classList.toggle('on', r.step === open);
      const name = button(names[i]!, () => this.open(id, r.step));
      name.disabled = !r.open;
      name.title = r.open ? T.openTip : T.cantOpen;
      name.dataset.open = '';
      const bin = button('', () => this.step(T.takeOutStep, () => api.setCutter(id, r.step, null)));
      bin.append(icon('trash'));
      bin.title = T.takeOut;
      bin.setAttribute('aria-label', `${T.takeOut}: ${names[i]!}`);
      bin.dataset.takeOut = '';
      row.append(name, bin);
      if (!r.fits) {
        const note = el('p', 'part-note', T.notMade);
        note.title = T.notMadeTip;
        row.append(note);
      }
      out.push(row);
    }
    this.cuts.replaceChildren(...out);
  }

  /** Works on the body of a cut in edit mode, or on the part itself again. */
  private open(part: number, cut: number | null): void {
    if (!this.ctx.view.edit.body.open({ part, cut })) this.ctx.status(T.cantOpen, 'problem');
  }
  private step(label: string, edit: () => api.Edit): void {
    this.steps(label, () => [edit()]);
  }
  private steps(label: string, edits: () => api.Edit[]): void {
    const { host } = this.ctx.session;
    void commitEditsOrReport(host, label, () => api.handEdits(edits(), host.companion), this.ctx.status, (notes) => notes.join(' ') || null);
  }

  dispose(): void {
    this.off();
    this.element.remove();
  }
}

/** The tools that change a shape in a way no net can say (rust/src/build/body/make.rs LOSE_LINES). Bridge is one between two parts alone. */
const LOSE_LINES: ReadonlySet<HullToolOp> = new Set(['subdivideParts', 'decimateParts', 'filletParts', 'shellPart', 'deformPart', 'symmetrizePart', 'conformToSurface']);

/** What tool `op` says before it runs on parts `ids` when one of them has lines that it can't keep; null for all else. The tool panel shows it under the tool's name. */
export function linesLost(host: { readonly design: api.Design; readonly companion: api.Companion }, op: HullToolOp, ids: readonly number[]): string | null {
  if (!LOSE_LINES.has(op) && !(op === 'bridge' && ids.length > 1)) return null;
  const curved = ids.some((id) => bodyOf(host.companion, id)?.lines.some((l) => !l.straight) && !shapedByHand(host.design, host.companion, id));
  return curved ? T.linesLost : null;
}
