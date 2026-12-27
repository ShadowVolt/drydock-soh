// SPDX-License-Identifier: MIT
// Firing Point, on the card of a picked fire control station or console: At Station, or Pick and then a click in the view
// (../firing-tool.ts), and its place as three numbers. While one is picked, a mark and a line to it show in the view
// (../firing-marks.ts).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { rowOf } from '../../view/part-rows';
import { commitEditsOrReport } from '../../workspaces';
import { panelForm } from '../costs';
import { objectName } from './attach-tool';
import type { InteriorDeps } from '../deps';
import { FiringMarks } from '../firing-marks';
import type { ToolForm } from '../tool-form';

/** The one picked part, when ships fire from it: a fire control station or console. Else null. */
export function fireControl(d: InteriorDeps): number | null {
  const { ids } = d.ctx.selection;
  const type = ids.length === 1 ? rowOf(d.host().design, ids[0]!)?.type : undefined;
  return type === api.PART_TYPES.StationFireControl || type === api.PART_TYPES.ConsoleFireControl ? ids[0]! : null;
}

export function setFiringPoint(d: InteriorDeps, station: number, to: api.FireFrom): Promise<unknown> {
  return commitEditsOrReport(d.host(), TEXT.interior.firing.label.set, () => [api.setFiringPoint(station, to)], d.ctx.status);
}

export class FiringRow {
  readonly element = el('div', 'firing-row');
  private readonly form: ToolForm;
  private readonly marks: FiringMarks;
  private station: number | null = null;
  private point: api.FiringPoint | null = null;
  /** A place being typed: it is made once the field is left, as each key would else be a step. */
  private typed: api.Vec3 | null = null;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.firing;
    this.marks = new FiringMarks(d);
    const f = (this.form = panelForm(d));
    this.element.append(f.element);
    this.element.hidden = true;
    f.choice<'station' | 'pick'>(t.title, [['station', t.atStation], ['pick', t.pick]], () => (this.point?.atStation ? 'station' : 'pick'), (v) => {
      const station = this.station;
      if (station === null) return;
      if (v === 'pick') d.state.openTool('firingPoint', { part: station });
      else if (!this.point?.atStation) void setFiringPoint(d, station, 'station');
    });
    ([0, 1, 2] as const).forEach((k) => {
      f.length(t.place[k]!, () => this.at()[k]!, (ft) => {
        this.typed = this.at().map((x, i) => (i === k ? ft : x)) as unknown as api.Vec3;
      });
    });
    for (const i of f.element.querySelectorAll('input')) i.addEventListener('blur', () => this.take());
    f.words(() => {
      const part = this.point?.part;
      return part == null ? '' : t.on(objectName(d, part));
    });
    f.words(() => (this.point?.lost ? t.lost : ''), () => 'problem');
  }

  /** Shows the firing point of `station`; null: there is none to show. */
  show(station: number | null): void {
    if (station !== this.station) this.typed = null;
    this.station = station;
    this.point = station === null ? null : this.read(station);
    this.element.hidden = this.point === null;
    this.marks.show(this.point === null ? null : station, this.point?.at ?? null);
    if (this.point) this.form.show();
  }

  dispose(): void {
    this.marks.dispose();
    this.form.dispose();
    this.element.remove();
  }

  private at(): api.Vec3 {
    return this.typed ?? this.point?.at ?? [0, 0, 0];
  }
  private read(station: number): api.FiringPoint | null {
    const { design, companion } = this.d.host();
    try {
      return api.firingPoint(design, companion, station);
    } catch (e) {
      console.warn(`the firing point was refused: ${e instanceof Error ? e.message : String(e)}`);
      return null;
    }
  }
  /** It stays with the part it was picked on. */
  private take(): void {
    const [at, station, part] = [this.typed, this.station, this.point?.part ?? null];
    this.typed = null;
    if (!at || station === null || at.every((x, k) => x === this.point?.at[k])) return;
    void setFiringPoint(this.d, station, { at, ...(part === null ? {} : { part }) });
  }
}
