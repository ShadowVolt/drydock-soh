// SPDX-License-Identifier: MIT
// Parametric primitive card shown in ItemPanel when a single selected Body has an intact primitive recipe.
// Displays a Parametric badge, live ADD_ROWS[kind] inputs committing api.setPrimitive (preserving pose),
// an Edit Shape (Tab) trigger with zero barrier, and an inline Convert to Loft (axis/sections) control.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { button, field, lengthText, TypedField } from '../interior/fields';
import { el, setText } from '../systems/dom';
import { parseLength } from '../units';
import { bodyOf } from '../view/drawn-forms';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { ADD_ROWS, addDefaults, lengthRefusal, type AddKind, type AddOptions } from './add-shapes';

const AXES = ['x', 'y', 'z'] as const;
const SLOPES = ['x+', 'x-', 'y+', 'y-'] as const;
const MIN_SIDES = 3;
const MAX_SIDES = 64;
const MIN_SECTIONS = 2;
const MAX_SECTIONS = 15;

/** Build AddOptions from a BodyPrimitive so we can reuse lengthRefusal. */
function optsFromPrimitive(p: api.BodyPrimitive): AddOptions {
  const base = addDefaults(p.kind);
  return {
    ...base,
    sizeFt: p.sizeFt ?? base.sizeFt,
    radiusFt: p.radiusFt ?? base.radiusFt,
    heightFt: p.heightFt ?? base.heightFt,
    ringRadiusFt: p.ringRadiusFt ?? base.ringRadiusFt,
    tubeRadiusFt: p.tubeRadiusFt ?? base.tubeRadiusFt,
    sides: p.sides ?? null,
    axis: p.axis ?? base.axis,
    slope: p.slope ?? base.slope,
  };
}

/** Default Loft section count for a primitive kind. */
export function defaultLoftSections(kind: AddKind): number {
  return kind === 'sphere' || kind === 'capsule' ? 5 : 3;
}

export class PrimitiveCard {
  readonly element = el('section', 'module-row primitive-card');
  private readonly head = el('div', 'kind-badge-row');
  private readonly title = el('span', 'primitive-title');
  private readonly badge = el('span', 'kind-badge auto', TEXT.primitive.badge);
  private readonly rowsWrap = el('div', 'primitive-rows');
  private readonly actions = el('div', 'primitive-actions');
  private readonly editBtn: HTMLButtonElement;
  private readonly convertToggleBtn: HTMLButtonElement;
  private readonly convertBox = el('div', 'primitive-convert');
  private readonly convertAxisBtns = new Map<typeof AXES[number], HTMLButtonElement>();
  private readonly convertSectionsInput: HTMLInputElement;
  private readonly convertErr = el('p', 'msg problem');
  private readonly err = el('p', 'msg problem');

  private partId: number | null = null;
  private renderedKey = '';
  private convertOpen = false;
  private convertAxis: 'x' | 'y' | 'z' = 'z';
  private convertSections = 3;
  private currentKind: AddKind | null = null;

  constructor(
    private readonly ctx: WorkspaceContext,
    private readonly onConverted: (part: number) => void = () => undefined,
  ) {
    this.element.hidden = true;
    this.badge.title = TEXT.primitive.badgeTip;
    this.head.append(this.title, this.badge);

    this.editBtn = button(TEXT.primitive.editShape, () => {
      if (!this.ctx.view.edit.on) this.ctx.view.edit.toggle();
    });
    this.editBtn.dataset.editShape = '';
    this.editBtn.title = TEXT.primitive.editShapeTip;

    this.convertToggleBtn = button(TEXT.primitive.convertToLoft, () => {
      this.convertOpen = !this.convertOpen;
      if (this.convertOpen && this.currentKind) {
        this.convertAxis = 'z';
        this.convertSections = defaultLoftSections(this.currentKind);
        this.convertSectionsInput.value = String(this.convertSections);
        this.syncConvertAxis();
      }
      this.convertErr.hidden = true;
      this.convertBox.hidden = !this.convertOpen;
    });
    this.convertToggleBtn.dataset.convertToLoft = '';
    this.convertToggleBtn.title = TEXT.primitive.convertToLoftTip;

    this.actions.append(this.editBtn, this.convertToggleBtn);

    // Inline Convert to Loft controls: local axis + section count + Convert/Cancel.
    const axisSeg = el('div', 'seg');
    axisSeg.setAttribute('role', 'group');
    for (const a of AXES) {
      const b = button(TEXT.add.axes[a], () => {
        this.convertAxis = a;
        this.syncConvertAxis();
      });
      b.dataset.axis = a;
      this.convertAxisBtns.set(a, b);
      axisSeg.append(b);
    }

    this.convertSectionsInput = document.createElement('input');
    this.convertSectionsInput.type = 'text';
    this.convertSectionsInput.spellcheck = false;
    this.convertSectionsInput.dataset.field = 'convert-sections';
    this.convertSectionsInput.setAttribute('aria-label', TEXT.primitive.sections);
    this.convertSectionsInput.value = String(this.convertSections);
    this.convertSectionsInput.addEventListener('input', () => {
      this.convertErr.hidden = true;
    });

    const convertConfirm = button(TEXT.primitive.convert, () => void this.runConvert(), 'primary');
    convertConfirm.dataset.convertConfirm = '';
    const convertCancel = button(TEXT.primitive.cancel, () => {
      this.convertOpen = false;
      this.convertErr.hidden = true;
      this.convertBox.hidden = true;
    });
    convertCancel.dataset.convertCancel = '';

    const convertBtns = el('div', 'primitive-actions');
    convertBtns.append(convertConfirm, convertCancel);
    this.convertErr.hidden = true;
    this.convertBox.append(
      field(TEXT.primitive.axis, axisSeg),
      field(TEXT.primitive.sections, this.convertSectionsInput),
      this.convertErr,
      convertBtns,
    );
    this.convertBox.hidden = true;

    this.err.hidden = true;
    this.err.dataset.role = 'refusal';

    this.element.append(this.head, this.rowsWrap, this.err, this.actions, this.convertBox);
  }

  private syncConvertAxis(): void {
    for (const [a, b] of this.convertAxisBtns) {
      const on = a === this.convertAxis;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
    }
  }

  /** Shows the card for the given selected part IDs (in Object mode). */
  show(ids: readonly number[]): void {
    const { edit } = this.ctx.view;
    const { companion } = this.ctx.session.host;
    const id = !edit.on && ids.length === 1 ? ids[0]! : null;
    const prim = id !== null ? (bodyOf(companion, id)?.primitive ?? null) : null;
    const visible = id !== null && prim !== null;
    this.element.hidden = !visible;
    if (!visible) {
      this.partId = null;
      this.currentKind = null;
      this.renderedKey = '';
      this.convertOpen = false;
      this.convertBox.hidden = true;
      this.err.hidden = true;
      return;
    }
    if (this.partId !== id) {
      this.convertOpen = false;
      this.convertBox.hidden = true;
      this.convertErr.hidden = true;
      this.err.hidden = true;
    }
    this.partId = id;
    this.currentKind = prim.kind;
    setText(this.title, TEXT.add[prim.kind]);
    this.renderRows(id, prim);
  }

  /** Convenience refresh using current selection. */
  update(): void {
    this.show(this.ctx.selection.ids);
  }

  private renderRows(part: number, prim: api.BodyPrimitive): void {
    const units = this.ctx.units();
    const key = JSON.stringify([part, units, prim]);
    if (key === this.renderedKey) return;
    this.renderedKey = key;

    const A = TEXT.add;
    const opts = optsFromPrimitive(prim);
    const out: HTMLElement[] = [];

    for (const rowKey of ADD_ROWS[prim.kind]) {
      if (rowKey === 'type' || rowKey === 'look') continue;
      if (rowKey === 'sizeFt') {
        const size = opts.sizeFt;
        AXES.forEach((ax, i) => {
          const tf = new TypedField<string>({
            unit: () => units,
            take: (text) => {
              const ft = parseLength(text, units);
              if (ft === null) return TEXT.units.notALength(text);
              const nextSize: api.Vec3 = [
                i === 0 ? ft : size[0],
                i === 1 ? ft : size[1],
                i === 2 ? ft : size[2],
              ];
              return this.commitLength(part, prim, 'sizeFt', { ...prim, sizeFt: nextSize });
            },
          });
          tf.input.dataset.field = `primitive-size-${ax}`;
          tf.input.setAttribute('aria-label', `${A.size} ${A.axes[ax]}`);
          tf.show(lengthText(size[i]!, units), `${part}:${rowKey}:${ax}`);
          const line = el('div', 'prop');
          line.dataset.path = `sizeFt.${i}`;
          line.append(el('span', 'name', i === 0 ? A.size : ''), tf.element);
          out.push(line);
        });
        continue;
      }
      if (rowKey === 'radiusFt' || rowKey === 'heightFt' || rowKey === 'ringRadiusFt' || rowKey === 'tubeRadiusFt') {
        const label = A[rowKey === 'radiusFt' ? 'radius' : rowKey === 'heightFt' ? 'height' : rowKey === 'ringRadiusFt' ? 'ringRadius' : 'tubeRadius'];
        const val = opts[rowKey];
        const tf = new TypedField<string>({
          unit: () => units,
          take: (text) => {
            const ft = parseLength(text, units);
            if (ft === null) return TEXT.units.notALength(text);
            return this.commitLength(part, prim, rowKey, { ...prim, [rowKey]: ft });
          },
        });
        tf.input.dataset.field = `primitive-${rowKey}`;
        tf.input.setAttribute('aria-label', label);
        tf.show(lengthText(val, units), `${part}:${rowKey}`);
        out.push(field(label, tf.element, A[`${rowKey === 'radiusFt' ? 'radius' : rowKey === 'heightFt' ? 'height' : rowKey === 'ringRadiusFt' ? 'ringRadius' : 'tubeRadius'}Tip`]));
        continue;
      }
      if (rowKey === 'sides') {
        const cur = prim.sides ?? null;
        const tf = new TypedField<string>({
          take: (text) => {
            const t = text.trim();
            if (t === '' || t.toLowerCase() === A.round.toLowerCase()) {
              void this.commit(part, { ...prim, sides: null });
              return null;
            }
            const n = Number(t);
            if (!Number.isFinite(n)) return TEXT.toolPanel.notANumber(t);
            if (!Number.isInteger(n)) return TEXT.toolPanel.whole;
            if (n < MIN_SIDES || n > MAX_SIDES) return TEXT.primitive.sidesRange(MIN_SIDES, MAX_SIDES);
            void this.commit(part, { ...prim, sides: n });
            return null;
          },
        });
        tf.input.dataset.field = 'primitive-sides';
        tf.input.placeholder = A.round;
        tf.input.setAttribute('aria-label', A.sides);
        tf.show(cur === null ? '' : String(cur), `${part}:sides`);
        out.push(field(A.sides, tf.element, A.sidesTip));
        continue;
      }
      if (rowKey === 'axis') {
        const cur = opts.axis;
        const seg = el('div', 'seg');
        seg.dataset.path = 'axis';
        seg.setAttribute('role', 'group');
        for (const a of AXES) {
          const b = button(A.axes[a], () => {
            if (a !== cur) void this.commit(part, { ...prim, axis: a });
          });
          b.dataset.value = a;
          b.classList.toggle('on', a === cur);
          b.setAttribute('aria-pressed', String(a === cur));
          seg.append(b);
        }
        out.push(field(A.axis, seg, A.axisTip));
        continue;
      }
      if (rowKey === 'slope') {
        const cur = opts.slope;
        const seg = el('div', 'seg');
        seg.dataset.path = 'slope';
        seg.setAttribute('role', 'group');
        for (const s of SLOPES) {
          const b = button(A.slopes[s], () => {
            if (s !== cur) void this.commit(part, { ...prim, slope: s });
          });
          b.dataset.value = s;
          b.classList.toggle('on', s === cur);
          b.setAttribute('aria-pressed', String(s === cur));
          seg.append(b);
        }
        out.push(field(A.slope, seg, A.slopeTip));
      }
    }

    this.rowsWrap.replaceChildren(...out);
  }

  private commitLength(part: number, _prev: api.BodyPrimitive, key: string, next: api.BodyPrimitive): string | null {
    const refusal = lengthRefusal(next.kind, optsFromPrimitive(next), key);
    if (refusal !== null) return refusal(this.ctx.units());
    void this.commit(part, next);
    return null;
  }

  private async commit(part: number, next: api.BodyPrimitive): Promise<void> {
    this.err.hidden = true;
    const { host } = this.ctx.session;
    const errText = await commitEditsOrReport(host, TEXT.add[next.kind], [api.setPrimitive(part, next)], (msg, kind) => {
      if (kind === 'problem') {
        setText(this.err, msg);
        this.err.hidden = false;
      }
      this.ctx.status(msg, kind);
    });
    if (errText === null) {
      this.renderedKey = '';
      this.update();
    }
  }

  private async runConvert(): Promise<void> {
    const part = this.partId;
    if (part === null) return;
    const raw = this.convertSectionsInput.value.trim();
    const n = Number(raw);
    if (!Number.isInteger(n) || n < MIN_SECTIONS || n > MAX_SECTIONS) {
      setText(this.convertErr, TEXT.primitive.sectionsRange(MIN_SECTIONS, MAX_SECTIONS));
      this.convertErr.hidden = false;
      return;
    }
    this.convertErr.hidden = true;
    const opts: api.ConvertToFormOptions = { axis: this.convertAxis, sections: n };
    const { host } = this.ctx.session;
    const errText = await commitEditsOrReport(host, TEXT.primitive.convertToLoft, [api.convertToForm(part, opts)], (msg, kind) => {
      if (kind === 'problem') {
        setText(this.convertErr, msg);
        this.convertErr.hidden = false;
      }
      this.ctx.status(msg, kind);
    });
    if (errText === null) {
      this.convertOpen = false;
      this.convertBox.hidden = true;
      this.onConverted(part);
    }
  }

  dispose(): void {
    this.element.remove();
  }
}
