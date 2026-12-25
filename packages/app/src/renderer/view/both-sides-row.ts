// SPDX-License-Identifier: MIT
// Both Sides in the item panel: whether the picked Hull or Mesh part has its linked mirror image across the ship (rust/src/build/hull/both_sides.rs), and the box that makes
// it or takes it away, as one undo step. A form has the same box on its card. Not for what Drydock made for a room or a joint, nor for a part of a placed prop, which go
// with that.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { Check } from '../interior/fields';
import { el } from '../systems/dom';
import { reportRefusal, type WorkspaceContext } from '../workspaces';
import { acrossOf } from './drawn-forms';
import { ownBox, rowOf } from './part-rows';

/** A part that reaches this far over the ship's middle, in feet, lies across it, as in the core. */
const OVER_FT = 0.005;

/** Whether part `id` can have a linked mirror image at all, wherever it stands. */
function takesSides(d: api.Design, c: api.Companion, id: number): boolean {
  const type = rowOf(d, id)?.typeName;
  if (type !== 'Hull' && type !== 'Mesh') return false;
  const owners = [...Object.values(c.rooms?.rooms ?? {}), ...Object.values(c.rooms?.links ?? {}), ...Object.values(c.props?.placed ?? {})];
  return !owners.some((o) => o.parts.some((p) => ('part' in p ? p.part : p.id) === id));
}
function overMiddle(d: api.Design, id: number): boolean {
  const box = ownBox(d, id);
  return box !== null && box.min[0]! < -OVER_FT && box.max[0]! > OVER_FT;
}

export class BothSidesRow {
  readonly element = el('div', 'item-group both-sides-row');
  private readonly check = new Check(TEXT.model.form.card.bothSides, (on) => void this.set(on));
  private id: number | null = null;

  constructor(private readonly ctx: WorkspaceContext) {
    this.element.hidden = true;
    this.element.append(this.check.element);
  }

  /** Shows the row for the selected parts `ids`. */
  show(ids: readonly number[]): void {
    const { design: d, companion: c } = this.ctx.session.host;
    const id = ids.length === 1 ? ids[0]! : null;
    this.id = id !== null && takesSides(d, c, id) ? id : null;
    this.element.hidden = this.id === null;
    if (this.id === null) return;
    const t = TEXT.model.form.card;
    const on = acrossOf(c, this.id) !== null;
    const why = !on && overMiddle(d, this.id) ? t.overMiddle : null;
    this.check.show(on, why);
    this.check.element.title = why ?? t.bothSidesTip;
  }

  dispose(): void {
    this.element.remove();
  }

  private async set(on: boolean): Promise<void> {
    const { id, ctx } = this;
    if (id === null) return;
    try {
      const change = await ctx.session.host.edit(TEXT.model.form.label.bothSides, [api.setBothSides(id, on)]);
      const warned = change?.warnings ?? [];
      if (warned.length) ctx.status(warned.map((w) => w.short).join(', '), 'warning');
    } catch (err) {
      reportRefusal(err, ctx.status);
    }
    this.show([id]);
  }
}
