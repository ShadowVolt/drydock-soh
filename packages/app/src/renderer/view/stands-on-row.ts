// SPDX-License-Identifier: MIT
// Stands On: the hull form, or the body that keeps its lines, a picked part goes along with when that changes (rust/src/build/hull/bodies.rs), and the choice of another, or
// none, as one undo step (api.setStandsOn). It shows in the item panel for one picked Hull or Mesh part, while the ship has a form or a body. Not for what Drydock made for a
// room or a joint, which goes with that. A form stands on another only when it is set, so for one the list begins with Nothing. A body is asked about as any part is.
import './stands-on-row.css';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';
import { reportRefusal, type WorkspaceContext } from '../workspaces';
import { carriersOf, formsOf, linkedWith } from './drawn-forms';
import { ownBox, partRows, rowOf } from './part-rows';
import { rowLabel } from './picking';

/** As far from a form's skin as the core still takes a part for standing on it (bodies.rs), and a little more: 5 cm in feet. */
const NEAR_FT = 0.17;
/** The choice that leaves it to what the part touches. */
const TOUCHES = 'touches';

/** The forms and bodies part `id` can stand on, in the ship's order: all but itself and its own copies. None for a part that never stands on one. */
export function formsFor(d: api.Design, c: api.Companion, id: number): number[] {
  const forms = carriersOf(c);
  const type = rowOf(d, id)?.typeName;
  if (!forms.size || (type !== 'Hull' && type !== 'Mesh')) return [];
  if ([...Object.values(c.rooms?.rooms ?? {}), ...Object.values(c.rooms?.links ?? {})].some((o) => o.parts.some((p) => p.part === id))) return [];
  const own = new Set([id, ...linkedWith(c, id).map((m) => m.id)]);
  return partRows(d).filter((r) => forms.has(r.id) && !own.has(r.id)).map((r) => r.id);
}

/** Whether form `on` stands on `id` already, by itself or over others. */
export function standsOver(c: api.Companion, on: number, id: number): boolean {
  const set = c.drawings?.standsOn ?? {};
  const seen = new Set<number>();
  for (let at: number | 'none' | undefined = on; typeof at === 'number' && !seen.has(at); at = set[at]) {
    if (at === id) return true;
    seen.add(at);
  }
  return false;
}

export class StandsOnRow {
  readonly element = el('section', 'module-row stands-on-row');
  private readonly select = el('select', 'stands-on');
  private id: number | null = null;
  /** What the shown part touches, as asked last. */
  private asked: { readonly d: api.Design; readonly c: api.Companion; readonly id: number; readonly forms: readonly number[] } | null = null;

  constructor(protected readonly ctx: WorkspaceContext) {
    const t = TEXT.model.form.standsOn;
    this.element.hidden = true;
    this.select.title = t.tip;
    this.select.setAttribute('aria-label', t.title);
    this.select.dataset.standsOn = '';
    this.select.addEventListener('change', () => void this.set(this.select.value));
    this.element.append(el('h4', '', t.title), this.select);
  }

  /** Shows the row for the selected parts `ids`. */
  show(ids: readonly number[]): void {
    const { design: d, companion: c } = this.ctx.session.host;
    const id = ids.length === 1 ? ids[0]! : null;
    const forms = id === null ? [] : formsFor(d, c, id);
    this.id = forms.length ? id : null;
    this.element.hidden = this.id === null;
    if (this.id === null) return;
    const t = TEXT.model.form.standsOn;
    const name = (part: number): string => rowLabel(rowOf(d, part)!, c);
    const option = (value: string, words: string): HTMLOptionElement => {
      const o = el('option', '', words);
      o.value = value;
      return o;
    };
    const now = c.drawings?.standsOn?.[this.id];
    const isForm = formsOf(c).has(this.id);
    const own: HTMLOptionElement[] = [];
    if (!isForm) {
      // What it would touch isn't known while something is set.
      const near = now === undefined ? this.touched(d, c, this.id, forms) : [];
      own.push(option(TOUCHES, near.length ? t.touches(near.map(name).join(', ')) : t.nothingNear));
    }
    own.push(option('none', t.none));
    this.select.replaceChildren(...own, ...forms.map((f) => option(String(f), name(f))));
    this.select.value = now === undefined ? (isForm ? 'none' : TOUCHES) : String(now);
  }

  dispose(): void {
    this.element.remove();
  }

  /** The forms part `id` stands on by itself. Only those near it are asked about. */
  private touched(d: api.Design, c: api.Companion, id: number, forms: readonly number[]): readonly number[] {
    const was = this.asked;
    if (was && was.d === d && was.c === c && was.id === id) return was.forms;
    const box = ownBox(d, id);
    const near = forms.filter((f) => {
      const b = ownBox(d, f);
      return box && b && [0, 1, 2].every((k) => box.min[k]! <= b.max[k]! + NEAR_FT && b.min[k]! <= box.max[k]! + NEAR_FT);
    });
    this.asked = { d, c, id, forms: near.filter((f) => api.standsOn(d, c, f).parts.includes(id)) };
    return this.asked.forms;
  }

  private async set(value: string): Promise<void> {
    const id = this.id;
    const host = this.ctx.session.host;
    if (id === null) return;
    const t = TEXT.model.form.standsOn;
    const isForm = formsOf(host.companion).has(id);
    const on = value === TOUCHES || (isForm && value === 'none') ? null : value === 'none' ? value : Number(value);
    if (isForm && typeof on === 'number' && standsOver(host.companion, on, id)) {
      this.ctx.status(t.circle, 'warning');
      this.show([id]);
      return;
    }
    if (on === (host.companion.drawings?.standsOn?.[id] ?? null)) return;
    try {
      await host.edit(t.label, [api.setStandsOn(id, on)]);
    } catch (err) {
      reportRefusal(err, this.ctx.status);
      this.show([id]);
    }
  }
}
