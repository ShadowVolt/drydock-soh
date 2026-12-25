// SPDX-License-Identifier: MIT
// A hallway's own way, typed: its width and height, the height of its ends, and the roll of each stretch. The hands pull all of it in the view.
import * as api from '@drydock-soh/core/api';
import { roomRefOf } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { runWith } from '../corridor-run';
import { pickedRun } from '../corridor-tool';
import type { InteriorDeps } from '../deps';
import { button, Check } from '../fields';
import { hallTools } from '../hall/hall-pane';
import { degreesField, type Field, form, lengthField, shown } from '../joint-form';
import { commitRooms } from '../room-edits';

const C = TEXT.interior.corridor;

export class WayForm {
  readonly el: HTMLElement;
  private readonly width: Field<number>;
  private readonly height: Field<number>;
  /** Its cross-sections, in the pane beside the view. */
  private readonly sections = button(TEXT.interior.hallShape.open, () => hallTools(this.d.ctx)?.toggle(), 'sections');
  private readonly alike = new Check(TEXT.interior.hallShape.alike, (on) => void hallTools(this.d.ctx)?.acts.alike(on));
  private readonly smooth = new Check(TEXT.interior.hallShape.smooth, (on) => void hallTools(this.d.ctx)?.acts.smooth(on));
  private readonly shaped = el('div', 'checks');
  private readonly start: Field<number>;
  private readonly end: Field<number>;
  private readonly rolls = el('div');
  private readonly rollFields: Field<number>[] = [];

  constructor(private readonly d: InteriorDeps) {
    const units = (): ReturnType<InteriorDeps['ctx']['units']> => d.ctx.units();
    this.width = lengthField(units, C.width, (width) => this.give(C.label.size, (run) => ({ ...run, width })), { least: 1 });
    this.height = lengthField(units, C.height, (height) => this.give(C.label.size, (run) => ({ ...run, height })), { least: 1 });
    const raise = (end: 'start' | 'end') => (to: number): void => this.give(C.label.height, (run) => runWith(run, { kind: 'height', end }, { by: to - endHeight(run, end) }));
    this.start = lengthField(units, C.start, raise('start'), { tip: C.heightTip });
    this.end = lengthField(units, C.finish, raise('end'), { tip: C.heightTip });
    this.sections.title = TEXT.interior.hallShape.openTip;
    this.shaped.append(this.alike.element, this.smooth.element);
    this.el = form(el('h4', undefined, C.way), this.sections, this.shaped, this.width, this.height, this.start, this.end, this.rolls, el('p', 'joint-note', C.hint));
  }
  show(): void {
    const p = pickedRun(this.d);
    this.el.hidden = !p;
    if (!p) return;
    const { run } = p;
    const tools = hallTools(this.d.ctx);
    this.sections.classList.toggle('on', tools?.shown ?? false);
    this.shaped.hidden = !tools?.shown;
    this.alike.show(run.shape?.half ?? true);
    this.smooth.show(run.shape?.smooth ?? false);
    this.width.show(run.width, p.room);
    this.height.show(run.height, p.room);
    for (const [f, end] of [[this.start, 'start'], [this.end, 'end']] as const) {
      f.show(endHeight(run, end), p.room);
      shown(f, !run.closed && !run.down);
    }
    while (this.rollFields.length < run.legs.length) {
      const i = this.rollFields.length;
      const f = degreesField(C.roll(i + 1), (deg) => this.give(C.label.roll, (r) => runWith(r, { kind: 'roll', leg: r.legs[i]!.id }, { by: (deg * Math.PI) / 180 - (r.legs[i]!.roll ?? 0) })), C.rollTip);
      this.rollFields.push(f);
      this.rolls.append(f.el);
    }
    this.rollFields.forEach((f, i) => {
      const l = run.legs[i];
      f.show(l ? ((l.roll ?? 0) * 180) / Math.PI : null, p.room);
      shown(f, l !== undefined);
    });
  }
  private give(label: string, change: (run: api.Run) => api.Run): void {
    const p = pickedRun(this.d);
    if (p) void commitRooms(this.d, label, [p.room], [api.editCorridor(roomRefOf(p.room), change(p.run))]).then((made) => {
      if (!made) this.show();
    });
  }
}
const endHeight = (run: api.Run, end: 'start' | 'end'): number => (end === 'start' ? run.start : run.legs.at(-1)!.to)[2];
